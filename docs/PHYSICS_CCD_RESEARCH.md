# Continuous collision detection research

The later scalability assignment adds an opt-in causal budget and
conservative angular prefix proofs to this pipeline. The original global
budget remains available. [Scalability design and measurements](PHYSICS_CCD_SCALABILITY.md)

## Baseline pipeline

The runtime reconciles structural commands before a scheduled update
and invokes gameplay inputs once per admitted fixed tick. The world
backs up poses and velocities, integrates gravity and persistent force
and torque for the full tick, and detects contacts at current poses.
The AABB tree caches checked tight shapes and retains fat proxy bounds.
Canonical circle and box manifolds produce one or two contact rows.
Physical rows use configured restitution mixing, geometric-mean
friction and one normal/tangent pair per point. The warm-start cache
uses stamped persistent features. Support-conditioned restitution
classifies marginal corner contacts before applying cached impulses.

The discrete solver iterates velocities, integrates poses with
semi-implicit Euler, and then corrects penetration and refreshes the
cache. Temporal contact batches describe geometry observed before
integration. Detailed batches also preserve incoming motion before
warm start and final velocity impulses. The fixed tick publishes only
on success. Failed steps restore poses and velocities from after
runtime inputs and invalidate derived state.
[Discrete solver](PHYSICS_SIMULATION.md) ·
[Analytic casts and contact detail](PHYSICS_QUERIES_AND_CONTACTS.md)

## Architecture comparison

| Approach | Consequences for this solver |
| --- | --- |
| Motion-based subdivision | Reuses collision detection but repeats substantial tree and solver work. A 20 m displacement compared with a 0.01 m target scale can require thousands of subdivisions. A grazing chord can be shorter than any selected sample interval. Reapplying each tick's force or warm-start history also changes integration semantics. |
| Speculative contacts | Can constrain approach using predicted separation. A future supporting face or closest feature is ambiguous at corners. A conservative constraint can block a path that stays clear, and an early bounce spends the remaining tick at the wrong velocity. |
| Analytical time of impact | Gives exact entry intervals within floating-point precision for fixed-orientation primitives. Relative translation handles moving targets. The existing solver can resolve at impact, with trajectories rebuilt after a velocity change. Work needs explicit limits on sweeps and impacted contact graphs. |
| Hybrid discrete and TOI | Keep the existing discrete solve for initial and persistent contacts, then add TOI advancement and cold impact solves during pose integration. This retains one force integration, one scheduler tick and ordinary support-conditioned warm starting. Existing neighbors of an impact can participate without speculative constraints. |

The chosen hybrid uses the analytical casts from the previous
assignment. It advances the whole world on one clock and solves only
the newly hit pairs and their touching dynamic contact networks.
The swept tree keeps independent moving proxies and borrows static
leaves from the ordinary index. Current-pose queries and contact
observations keep their existing ownership. Fixed
orientation supports exact relative translational sweeps. A spinning
circle keeps the same occupied geometry. A rotating rectangle changes
its support features and requires a different TOI algorithm. Its
conservative sweep bounds can discover potential pairs for diagnostics,
while the existing discrete path handles their actual contacts.

Use per-body opt-in to identify which pairs need continuous treatment.
The ordinary solver remains the default. Keep configuration on the
world so existing descriptor literals and authored scenes retain their
meaning. Publish transient TOI events in a separate bounded stream.
This keeps ordinary begin/end and detailed contact consumers on the
original discrete observation cadence.
