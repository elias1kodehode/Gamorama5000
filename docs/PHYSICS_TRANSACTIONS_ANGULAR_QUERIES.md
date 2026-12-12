# Physics transactions, rotational sweeps and angular sensors

## Transactional editing

Call `world.apply_edits(&operations, policy)` for a set of existing
identities. Each body patch can replace its pose, velocity, persistent
force, mass, or CCD setting. Pose includes orientation, velocity includes
spin and force includes torque. Each collider patch can replace the
descriptor, including primitive dimensions, friction, restitution,
filter, category and sensor classification, and can change continuous
sensor opt-in. Body kind and structural creation or removal retain their
individual interfaces.

Every handle is validated. Operations are grouped by owning body and
the last supplied value for each whole property wins. Validation uses
the surviving final values. A later edit can supersede an invalid
earlier proposed value in the same property. Losing values do not
become world state. `PhysicsEditError2d::Operation` gives the zero-based
input index for a rejected handle or surviving value. An interaction
between mass and geometry is attributed to the later contributing edit.

| Edit or check | Treatment |
| --- | --- |
| Pose and orientation | Available on all bodies. Geometry is visible to the next query |
| Linear and angular velocity | Available on dynamic and kinematic bodies |
| Persistent force, torque and mass | Dynamic bodies |
| Collider dimensions, material, classification and filters | Any live collider |
| Physical CCD | Dynamic bodies |
| Continuous sensor opt-in | Requires a sensor in the final descriptor. Changing away from sensor removes its opt-in |
| Momentum policy | Preserve current linear and angular velocities, unless the patch replaces them |
| Effective inertia | Recomputed from final mass and final shape. A body without a collider uses its final bare inertia |
| Structural edits and body kind changes | Outside the transaction API |

Velocity preservation has the same physical consequence as the
individual mass and shape setters. Linear momentum can change when mass
changes and angular momentum can change when effective inertia changes.
Use explicit velocity fields when an application requires a different
policy. No impulse or repeated momentum scaling is implicit.

`ClearancePolicy2d::Ignore` is the default. `Require` checks every
transformed collider against the proposed final shapes of the other
colliders. The edited collider's old geometry is excluded. Options
control whether surface touching, sensors and reciprocal masks count.
Changed geometry can fail against an existing overlap. An edit that
changes only non-geometric fields does not recheck the overlap. A rejection
reports the edited and blocking collider in deterministic dense order.
Clearance can read the maintained index and overlay pending edits and
the final drafts. If the transaction could exhaust the historical scan
budget, clearance uses the dense scan to preserve rejection precedence.
The scan is bounded to 1,000,000 examinations and the edit batch to
16,384 input records.

The engine allocates and validates drafts before commit. It does not
clone live body storage or consume a snapshot. A rejected transaction
leaves token, generations, query state, history, caches and tick intact.
In-place success preserves existing handles. Geometry and indexed policy
edits mark spatial data for refresh. Velocity and material alone keep
an already synchronized index clean. Motion, mass, shape and policy
revisions invalidate warm-start entries selectively. Existing detailed
end reasons reflect geometry changes and filters. A no-op keeps
revisions and the index unchanged.

`PhysicsRuntime2d::apply_edits` performs an immediate edit between
updates, preserves ECS bindings, and reseeds changed tracked poses.
`TickInputs` continues to expose its existing inputs. The API owns no
queued transactions. Snapshots and forks retain their own previous
state and fresh-token rules.

~~~rust
use gamorama5000_engine::physics::{
    BodyId, BodyPatch2d, ClearancePolicy2d, ColliderId, ColliderPatch2d,
    MassProperties2d, PhysicsEdit2d, PhysicsEditError2d, PhysicsWorld2d, Shape2d,
};

fn grow(world: &mut PhysicsWorld2d, body: BodyId, fixture: ColliderId)
    -> Result<(), PhysicsEditError2d>
{
    let mut collider = ColliderPatch2d::default();
    let mut desc = world.collider(fixture)?.desc;
    desc.shape = Shape2d::Circle { radius: 0.4 };
    desc.material.restitution = 0.65;
    collider.desc = Some(desc);
    let mut body_patch = BodyPatch2d::default();
    body_patch.mass = Some(MassProperties2d { mass: 2.0, bare_inertia: 1.0 });
    world.apply_edits(
        &[PhysicsEdit2d::Body(body, body_patch), PhysicsEdit2d::Collider(fixture, collider)],
        ClearancePolicy2d::Require {
            allow_touching: true, include_sensors: false, respect_filters: true,
        },
    )?;
    Ok(())
}
~~~

## Closest rotational sweep

`query_rotational_sweep(RotationalSweep2d, GeometryFilter2d)` tests
current authoritative target poses and returns a value. The query shape
moves from its starting pose by a linear world-space displacement and
a counterclockwise angle around its moving center. Fraction 0 is the
start and 1 the end. Target velocities are not extrapolated. Center
endpoints remain in the physical pose domain and angular displacement
admits up to 64 revolutions in either direction. Arbitrary pivots and
all-hit output are outside the interface.

| Query motion | Geometry |
| --- | --- |
| Circle, with or without spin | Analytical translation. A stationary center uses initial overlap |
| Rectangle at fixed angle | Analytical translation |
| Rotating rectangle with stationary or translating center | Bounded angular first witness against a current circle or rectangle |
| Large displacement, full turns and multiple turns | Same centered sweep with conservative broad-phase bounds |
| A moving or rotating world target | Its current pose is held fixed for this query |

The shared query filter supports body types, sensor inclusion, categories,
accepted masks and handle exclusions. Observable impact fractions order
results, followed by collider ID for equality. `InitialOverlap` includes
initial touching. `Clear` indicates no supported intersection. An
earlier unresolved angular candidate produces `Inconclusive` with a
possible fraction and numerical or sample-limit reason. The result
contains the swept AABB and work counters. A confirmed hit supplies
position and orientation. Circle/rectangle angular entries can also
supply two surface witnesses and a target-to-moving normal. Angular
rectangle/rectangle pairs omit the possibly ambiguous manifold normal
and witnesses. Existing translation witness conventions are preserved.

The broad phase may refresh derived geometry. The query never changes
poses, velocities, impulses, tick, events or solver history. It borrows
the same CCD interval search as physical first-impact motion but uses
its own work counters and a configurable total of up to 262,144 samples.
Each angular pair admits 8,192 samples and depth 60. A thin overlap
may be numerically unresolved. An exact endpoint touch or exact tangent
may yield an inconclusive angular result. An angular impact is a witnessed
interior pose. Its time after the first uncertified interval is bounded
by 2e-7 of query fraction and 2e-7 m of relative point travel.
The analytical path retains established closed cast semantics.

~~~rust
use gamorama5000_engine::physics::{
    PhysicsError, PhysicsWorld2d, Pose2d, Shape2d,
    query::{AngularSweepOutcome2d, GeometryFilter2d, RotationalSweep2d},
};

fn clears_rotation(world: &mut PhysicsWorld2d) -> Result<bool, PhysicsError> {
    let sweep = RotationalSweep2d::new(
        Pose2d::default(),
        Shape2d::Box { half_extents: [1.5, 0.06] },
        [0.15, 0.0],
        std::f64::consts::TAU,
    );
    Ok(matches!(
        world.query_rotational_sweep(sweep, GeometryFilter2d::default())?.outcome,
        AngularSweepOutcome2d::Clear
    ))
}
~~~

## Angular sensor intervals

Existing per-collider continuous opt-in now covers angular motion.
Fixed orientations retain the analytical interval implementation.
Circle spin leaves occupied geometry unchanged. Rotating rectangles
can be sensors or visitors. Circle/rectangle and rectangle/rectangle
pairs support translation, simultaneous rotation and repeated visits.
Only accepted physical advancement segments are processed.

The traversal uses a signed separation gap and the relative boundary
speed bound from angular CCD. For intervals of half-width h, each
support gap changes by at most `L*h`. Using the signed gap also proves
persistent interior overlap when the upper bound is negative. As an
additional test, moving-face Taylor bounds account for projected
translation and bound the angular acceleration remainder. A signed
upper bound on every box separating axis can establish overlap.
The proof applies at all times in a segment, including when start
and end orientations coincide. Spatial and temporal subdivision is
chronological.

A crossing bracket may be resolved when the adjacent certified states
differ. Brackets may span up to 0.2 microseconds and 0.2 micrometres
of bounded relative point travel. The reported time is its midpoint.
Multiple distinct episodes require certified intervals between their
brackets. Smaller events nested in a single bracket are below the
distinguishable resolution. Ambiguous windows between equal states
produce coverage loss. A narrow terminal bracket at a tick or CCD cut
uses the adjoining proven state and the endpoint occupancy convention.
Exact tangencies may prove clear or produce a coverage gap. They are
never reported as a positive-duration visit on uncertain evidence.

Every pair segment is classified before its transitions are staged.
An unresolved pair reports `CoverageLost` at the start of that
segment and increments `inconclusive_angular_pairs`. Already committed
physical motion can still proceed. After all physical segments and
position correction, authoritative final occupancy is sampled
for unresolved cases. The segment has up to 64 interior episodes,
8,192 samples and depth 60. The observer's independent
`max_angular_samples_per_tick` defaults to 262,144. Set it to zero
for the prior endpoint-only angular policy and its
`unsupported_rotating_pairs` diagnostic. Both policies use the
existing `UnsupportedRotation` observation origin for coverage loss.
An exhausted event storage or transition budget still rejects the
tick transactionally, preserving earlier published windows and warm
state. Physical CCD uses its own limits.

## Windows sandbox

~~~powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-transactions-angular
python -B sandbox/tools/capture_physics_transactions_angular.py
~~~

- **1** opens transactions. Use **C**, **A**, **X**, **M**, **T** to capture,
  commit, reject blocked growth, edit two bodies, and restore.
- **2** opens public sweeps. **H** performs a full turn, **G** shows a clear
  sweep, **O** starts overlapping, **F** excludes the first target, and
  **U** demonstrates an inconclusive search. **Q/E** adjust angle and
  **Left/Right** adjust translation.
- **3** opens sensor observations. **V/O** choose the rotating sensor or
  visitor, **M** selects three turns, **K** uses persistent overlap, **B**
  shows impact-generated spin and **U** limits coverage.
  **N** steps, **P** toggles slow playback and **R** resets.

[Verification and profiling](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES_VERIFICATION.md)
