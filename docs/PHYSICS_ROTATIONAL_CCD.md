# Rotational CCD design notes

The baseline used a full circumscribed disk for a rotating rectangle's swept bounds, then excluded any angular pair before time-of-impact prediction. The motor and impact solver already integrate angular velocity and apply point impulses through inverse inertia. The search therefore extends the CCD candidate path without adding a second velocity solver.

| Approach | Assessment |
| --- | --- |
| Fixed angular steps | Endpoints can miss arbitrarily brief intersections. Circumscribed or displacement-grown bounds can certify safe time ranges, which is the useful part of this approach. |
| Conservative advancement | A fixed separating direction gives a lower bound on the next possible contact using relative motion and angular support speed. Repeated advances may converge slowly near a grazing root. |
| Interval refinement | With a bound on shape movement, a midpoint can certify a full interval. An ordered search can isolate the first crossing even after a full revolution. Inconclusive intervals require explicit handling. |
| Selected hybrid | Retain analytical linear casts. For rotation, certify time intervals with a support-motion bound, refine uncertain intervals in chronological order, and admit only geometrically witnessed impact. |

This uses the angular support-speed argument described by [Coumans, Continuous Collision Detection and Physics](https://www.gamedevs.org/uploads/continuous-collision-detection-and-physics.pdf), and chronological interval culling in the spirit of [Redon, Kheddar and Coquillart, Fast Continuous Collision Detection between Rigid Bodies](https://ai.stanford.edu/~latombe/cs326/2009/class6/redon.pdf). The latter uses interval arithmetic for feature equations. This implementation bounds motion with a Lipschitz inequality and uses floating-point tolerances.

## Sensor investigation

Sensors need segment-local entry and exit observations after the physical TOI loop accepts each segment. For fixed orientations, relative forward and reverse analytical convex casts can supply the entry and exit of the single intersection interval on a segment. Endpoint overlap supplies persistence. Stitch intervals across segments with canonical pair IDs and one original-tick timeline. This prevents a pre-impact trajectory from publishing a fictitious exit. Stage a separate observation stream transactionally, give it shared traversal and explicit observation limits, and leave the physical advance budget to physical contacts. Angular sensors can later reuse a bounded entry/exit search, including the remaining interval after each transition.

## Activation and capability

Call `world.set_body_ccd(dynamic_body, true)?` or use the equivalent
`PhysicsRuntime2d` method. For example, opt in a small stationary dynamic
circle when it can be struck by an ordinary kinematic paddle. The circle's
flag makes that pair eligible even when the paddle is moving only about
its center. On each post-impact segment a dynamic body from the solved
contact island is eligible for further impacts. With no eligible dynamic
body or with a filtered pair, normal discrete contact policy applies.
The flag remains application configuration on live bodies. Existing scene
files and serialized descriptors require no migration.

| Pair or motion | Continuous treatment |
| --- | --- |
| Circle against circle, including circle spin | Existing relative analytical cast |
| Circle against fixed-angle box, centers moving or stationary | Existing rounded-box cast |
| Fixed-angle box against fixed-angle box | Existing analytical separating-axis cast |
| Rotating box against circle, either or both translating | Bounded angular interval search |
| Rotating box against a fixed-angle or rotating box | Bounded angular interval search |
| Dynamic or kinematic rotating partner | Eligible with a dynamic flagged or affected participant |
| Angular motion without center translation or with full revolutions | Same search across the full relevant segment |
| Rounded shape or thin box grazing at numerical resolution | May reject as inconclusive |
| Initial touching, penetration, and shallow release | Existing contact episode with a bounded clearance band |
| Sensors | Discrete by default. Opt-in continuous translation is documented in the sensor guide |
| Public rotational sweep against current target poses | [Closest read-only angular query](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md) |

`CcdConfig2d::minimum_travel` still defaults to zero. For angular pairs it
compares against an upper bound on relative boundary travel over the
remaining segment. A nonzero threshold explicitly opts out eligible pairs
below that estimate. `max_advances` retains its existing meaning.
`CcdImpact2d::rotational` identifies impacts found on angular segments.
`CcdStats::rotating_candidates` counts candidates routed to angular CCD.
`angular_tests` and `angular_samples` count tested pairs and sampled times
on successful ticks.

## Interval rule and numerical limits

After forces and the initial contact solve, center and orientation evolve
at constant linear and angular velocities until the next impact. Let
`L = |vB - vA| + radiusA |ωA| + radiusB |ωB|`, with zero angular
radius for circles. Along any fixed separating direction, the maximum
change of the clearance in time `h` is bounded by `L h`. The
midpoint of an interval can therefore certify all times in the interval.
An angular swept box is bounded by both its circumscribed disk and
the initial box bounds expanded by the maximum angular point travel.
The intersection of those bounds is swept along the center's translation.

The narrow phase evaluates circle-to-box signed distance or four box face
axes in the relative center frame. For tighter bounds it linearizes
point projections along fixed axes and moving face axes. Each rectangle
point has centripetal acceleration bounded by its radius times
`ω²`. The resulting quadratic remainder bounds linearization error.
For two boxes the support of a linearized rectangle is the maximum of its
linear vertex projections. Subtracting that convex function gives a
concave lower-bound calculation whose minimum is attained at an interval
endpoint. For release, actual material witnesses and upper bounds across
moving faces certify that an interval stays within the contact band.

The ordered search splits potentially intersecting intervals left before
right. It verifies overlap at a sampled pose, accounting for a coordinate
and travel-scaled floating-point allowance of 32 machine epsilons.
Subintervals resolve toward 0.1 ns and 1 nm, or the spatial roundoff
allowance when larger. An overlap witness may follow the earliest
uncertified time by at most 0.2 µs and 0.2 µm of bounded relative
travel. An interval that still lacks a usable witness rejects the tick.
Exact tangencies, an exact endpoint touch without a measured overlap,
and insufficient floating-point clearance can produce this outcome.
The search depth is limited to 60 with 8,192 samples per pair and 262,144
per tick. Existing candidate, advance, solver and publication limits
remain in force.

The initial solve owns contact already present at the segment start.
After an impact, the previous solve's recovered touch also belongs to
that episode. Angular search rearms after clearance greater than 80 nm
and can exclude a shallow separation episode when its peak is bounded
below 160 nm. This suppresses duplicate tiny impacts around an existing
contact. It intentionally treats a separation and return confined to
that band as continuing contact. Persistent contact still uses the
ordinary discrete start/end phases and touching impact islands.

New impacts use the production manifold and contact-point velocities at
the advanced poses. The same friction, inverse inertia, support policy,
and restitution mix rules apply. The solver then repeats the searches
with the new velocities. Confirmed time estimates within the existing
1 ps grouping tolerance form canonical batches. An angular candidate
with a nearby witness can also join the batch if its actual geometry
overlaps at the earlier cut, including on a separate island. Near
simultaneous entries can occupy separate batches. The fraction is measured from the original
tick. A rejected tick preserves poses, velocities, and published history.

The search is built for the admitted f64 pose and velocity domain.
An otherwise valid initial state can generate a response outside the
existing velocity limits, particularly a tiny box with low inertia,
so the step rejects rather than clamping the impulse. Numerical behavior
and replay tests were measured on one Windows toolchain. Cross-platform
bitwise equality is outside this verification.

## Native smoke test

~~~powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-rotational-ccd
python sandbox/tools/capture_physics_ccd.py --rotational --out evidence/physics-rotational-ccd/native
~~~

- Select **1–9** for the pivot, thin paddle, clearance, combined motion,
  twin rotors, machinery, generated spin, multiple impacts, and full turn.
- Press **N** from reset. Compare the left discrete scene with the right
  continuous scene. The near miss should show zero hits. Spin transfer
  starts with a translational hit and follows with an angular hit.
- The pale outline marks the original box. The gold outline marks the
  impact orientation. Gold surface points and normal lines come from the
  engine's impact manifolds. The HUD shows fractions, angular sample
  counts and measured velocities.
- Use **Left / Right** for spin, **Up / Down** for translation, **F** for
  tick rate, **A / D** for size and **Q / E** for restitution.
  **P** toggles slow playback, **N** steps, **C** toggles CCD and **R** resets.
- Run the translational sandbox with `--physics-ccd` to revisit the peg
  and rebound fixtures.

The [angular motion interface](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md)
shares these conservative bounds for public closest sweeps and continuous
sensor intervals. Existing geometry casts retain their fixed-orientation
semantics.

[Verification and reproduction](PHYSICS_ROTATIONAL_CCD_VERIFICATION.md)
