# Proposed 2D physics architecture

Assignment 009A.0 established the design and checked several mechanisms in
isolation. The owner approved its initial research direction for 009A.1,
which verifies circle and oriented-box geometry in a standalone investigation.
Final production interfaces, numerical tolerances, scale ranges, broad-phase
selection and solver configuration remain proposals awaiting owner review.
Existing constraints are an engine-owned system, safe Rust, Windows-first
development with portable code where practical, and explicit approval for
dependencies and architectural changes.

The authored-scene sandbox was committed at the clean starting revision
`db0724e4a06f43098c7bf4e2816546e579e4648c`. Its external review and owner
smoke acceptance were still pending in the recorded milestone status.
[Project roadmap](ROADMAP.md) · [Scene architecture](SCENE_ARCHITECTURE.md)

## Requirements and initial scope

A **body** owns physical motion. A **collider** defines the shape, local
pose, material and filtering used for collision. A **contact manifold**
describes where two colliders touch, typically with one or more contact
points that share a normal. The **broad phase** finds potential pairs
using conservative bounds. The **narrow phase** computes contact geometry.
The **solver** adjusts motion to satisfy the resulting constraints.

| Requirement | Proposed scope | Representative acceptance scene |
| --- | --- | --- |
| Dynamic and static bodies | First vertical slice. Dynamic bodies have position, angle, linear/angular velocity, mass and inertia. Static shapes are immovable and carry zero inverse mass and inertia. | Falling ball, ricochet and multiple interacting circles. |
| Forces, torques and gravity | First vertical slice. Support additive forces/torques applied per tick, instantaneous impulses and a configurable gravity vector. | Free fall, torque-only rotation and impulse at an off-center point. |
| Shapes, contacts and response | Circles first. Complete the initial engine with circle–box and oriented box–box manifolds, angular response, stable limited penetration, restitution and friction. | Boxes settle on a floor, small stacks remain supported and impacts move multiple bodies. |
| Kinematic bodies | Add once dynamic/static contacts are sound, within the initial integration sequence. Start with prescribed velocities, use zero inverse mass/inertia, and let contacts move the dynamic side. A target-pose command can follow after behavior is specified. | A moving platform or game-driven character affects a dynamic box. Character controllers and stair behavior remain later work. |
| Filtering, sensors and spatial queries | Filtering belongs with colliders. Start with categories and masks. Add sensors with overlap transitions and read-only AABB/ray queries once contact events and collision indices are stable. | Static environment queries and trigger regions that leave body velocities unchanged. |
| Fixed-step, headless operation | Required before integrating a windowed demo. Gameplay can drive an integer number of ticks independently of rendering. | Same scripted inputs on headless and variable-rate render runs. |
| Sleeping, continuous collision detection, joints | Separate extensions. Sleeping relies on contact islands and sensible wake rules. CCD needs swept bounds, time-of-impact treatment and a work budget. Joints add persistent bilateral constraints. | Long-lived stacks, fast projectiles against thin obstacles, articulated bodies. |

Discretely sampled contacts can miss a fast body traversing a thin wall.
That case belongs in early regression fixtures as a documented limitation
until CCD is implemented. Kinematic velocity control is enough to
exercise game-driven motion without requiring a general-purpose
character controller. Keep body, collider, time and event concepts
compatible with a future 3D module. Implement the first module in 2D
with scalar angular velocity and inertia. A future 3D solver has vector
angular velocity, quaternions, inertia tensors and more complex
manifolds. A dimension-generic geometry or solver API would obscure the
early 2D contracts.
[Box2D simulation guide](https://box2d.org/documentation/md_simulation.html) ·
[Rapier Rust rigid-body guide](https://rapier.rs/docs/user_guides/rust/rigid_bodies/)

## Mathematical conventions, precision and units

### Coordinates and rendering conversion

Propose a Cartesian, right-handed 2D plane with +X right, +Y up, and +Z
out of the plane. Positive angles, angular velocity and torque are
counterclockwise in this plane. Use meters, seconds, kilograms and
radians as the simulation defaults. Standard gravity for a fixture
can be `g = (0, −9.81)` m/s². Games choose their own vector and scale.
For two planar vectors `a` and `b`, their cross product has only a Z
component, `cross(a,b) = a.x*b.y − a.y*b.x`. A scalar angular
velocity crossed with a lever arm is the in-plane vector
`omega × r = (−omega*r.y, omega*r.x)`. For example, positive angular
velocity makes the rightmost point of a circle move upward.

The existing drawing and camera conventions are Y-down, with positive
rotation clockwise. The application derives a render-world pose from
physics. For a rendering origin `o` and a positive scale `s` in logical
render units per meter, map a simulated position `(x,y)` to
`(o.x+s*x, o.y−s*y)` and use drawing angle `−theta`. The camera
then handles projection independently. Rendering sizes scale by `s`.
Convert picking/debug points and visual offsets through the same
mapping. Keep pixels, device scaling and camera zoom outside all
collision, force and tolerance calculations. Mapping a physics point
to drawing coordinates and back should be a fixture in the first
integration assignment.
[Current engine coordinate spaces](ARCHITECTURE.md#2d-coordinate-spaces)

### Motion and mass

For rigid bodies in the plane, write the center of mass as `x`, its
velocity as `v`, the orientation as `theta`, and angular velocity
as `omega`. Position changes at rate `v`, velocity at rate
`a = g + F/m` for a dynamic body, and `theta` at rate `omega`.
`F` is the net applied force excluding gravity. Linear momentum
is `p = m*v`. A force applied at lever arm `r` from the center
adds torque `tau = cross(r,F)`. The planar moment of inertia `I`
describes resistance to changes in spin. Angular acceleration is
`tau/I`, and angular momentum about the center is `I*omega`.
For a uniform solid disk, `I = m*r²/2`. For a uniform rectangle of
full width `w` and height `h`, `I = m*(w²+h²)/12`. Compound
mass properties also need the center of mass and parallel-axis
terms `m*d²` before multiple mass-bearing colliders are supported.

The solver uses inverse mass and inverse inertia, so zero inverse
values make static or kinematic endpoints immune to impulses.
A kinematic body still contributes its prescribed contact velocity.
A dynamic body must have finite positive mass and inertia.
A future rotation lock may set effective inverse inertia to zero
while keeping the body's mass and inertia valid. The current production
API applies the stored force and torque every step until overwritten.
Applying force changes velocity by the tick duration times acceleration.
Applying an impulse changes momentum immediately. A one-shot force
command is a possible future extension.
[David Baraff and Andrew Witkin, Physically Based Modeling course notes, SIGGRAPH 1997](https://www.cs.cmu.edu/~baraff/sigcourse/)

### Contact and impulse mathematics

Give the colliders a stable order A, B. Let `n` be the unit
normal pointing from A toward B, `q_A` and `q_B` corresponding
surface witnesses, and `d = dot(q_B−q_A,n)` their signed separation.
Positive `d` is a gap, zero is touching and negative is penetration.
Use the midpoint as a reporting position. During the solver, derive
lever arms `r_A` and `r_B` from a common world contact position
relative to the two centers of mass and keep local anchors to
update separation as positions change. A common impulse point keeps
the pair's linear and angular momentum accounting consistent for the
velocity solve. For a circle pair, the witnesses lie on the center
line and a normal impulse through that line produces zero torque.

Contact-point relative velocity is
`v_rel = (v_B + omega_B × r_B) − (v_A + omega_A × r_A)`.
The normal speed `vn = dot(v_rel,n)` is negative for approaching
bodies. An impact with coefficient of restitution `e` targets
separation speed `−e*vn_before` when the closing speed warrants a
bounce. For an isolated approaching contact, write
`k_n = inv_m_A + inv_m_B + inv_I_A*cross(r_A,n)² + inv_I_B*cross(r_B,n)²`.
If `k_n > 0`, its frictionless normal impulse magnitude is
`j_n = −(1+e)*vn/k_n`. The equal and opposite impulses are
`J_A = −j_n*n` and `J_B = +j_n*n`. Each body's velocity changes
by `inv_m*J` and its spin changes by `inv_I*cross(r,J)`.
A separating pair gets no new impact impulse. Zero effective
mass means there is no movable degree along the constraint.

Use `t = (−n.y,n.x)` for a perpendicular tangent. A tangent impulse
uses its own effective mass with `t` substituted for `n`. Static
friction attempts to cancel tangential slip inside the Coulomb bound
`|j_t| ≤ mu_s*j_n`. If it cannot hold, dynamic friction opposes the
slip using a smaller cap `mu_d*j_n` with `0 ≤ mu_d ≤ mu_s`.
The iterative solver applies these bounds to accumulated impulses
and only applies the change from the previous accumulation.
Mix coefficients through an explicit pair rule. Start the solver
experiment with specified pair coefficients and defer the material
mixing decision until it has test cases.

Internal equal and opposite impulses conserve linear momentum for an
isolated dynamic pair. Angular momentum in the plane also balances
for impulses at a common world point. External gravity, drives and
immovable geometry change the momentum budget. Kinetic energy is
`K = m*|v|²/2 + I*omega²/2` per dynamic body. The ideal isolated
frictionless elastic collision preserves kinetic energy. Restitution
below one removes normal relative kinetic energy, and friction
typically removes energy via slip. Gravity can trade potential and
kinetic energy. An iterative solver, a motor or a positional correction
can change measured energy. Match each invariant to its assumptions.
[Catto, Fast and Simple Physics using Sequential Impulses, GDC 2006](https://box2d.org/files/ErinCatto_SequentialImpulses_GDC2006.pdf) ·
[Baraff and Witkin, SIGGRAPH 1997 course notes](https://www.cs.cmu.edu/~baraff/sigcourse/)

### Precision and tolerances

Start feasibility and a first production proposal with `f64` for
body state, collision detection, effective mass, impulses and
accumulation. The initial shape and batch sizes leave room to
measure this choice. `f64` improves resolution when positions
are much larger than small contact gaps. A large global origin
still loses precision. Work with relative positions and, for
collision, local frames where practical. Drawing can continue
using its current numeric types after checked conversion. An
`f32` system uses half the bytes for comparable scalar arrays and
may improve cache/SIMD throughput. Using wider intermediates with
`f32` storage helps only computations performed before inputs or
write-back are rounded. Compare `f64`, `f32` and a justified mixed
path after declaring supported scene scales and measuring the
same numerical cases, sizes and operation counts. The successful
`f64` feasibility probes are not a precision comparison.

Reject nonfinite inputs, negative dimensions, invalid mass,
degenerate polygons and state changes that would exceed supported
domains. A finite input is not proof that its differences or
products remain representable. Validate operation results at
relevant boundaries and define practical world, size and mass
ranges before promising robust behavior. Avoid using a dimensionless
machine epsilon as a penetration distance. Define separate length
slop, speed threshold, normal/edge degeneracy criteria and numerical
test tolerances. For example, 0.005 m of contact slop is half of a
logical pixel at 100 units/m and 0.5% of a 1 m box. A 1 m/s bounce
threshold would be above the roughly 0.164 m/s velocity from a single
gravity tick at 60 Hz. These values are plausible solver-experiment
starting points for meter-scale fixtures, and neither is adopted as
a production constant. Use relative scale for nearly parallel edges
and normalize only after checking magnitude. Use exact ordering for
keys, with a documented tie-break when choosing geometrically near
equivalent axes. Approximate equality must not act as a sort
comparator.
[Rapier integration parameters and length scaling](https://rapier.rs/docs/user_guides/rust/integration_parameters/)

## Time integration and fixed-step policy

Explicit Euler advances position using the old velocity and then
updates velocity. Semi-implicit Euler updates velocity first and
advances using the new velocity. Both methods have first-order
position error under constant acceleration. For constant `a`,
their signed position errors at time `T` are respectively
`−a*T*h/2` and `+a*T*h/2`, where `h` is the timestep.
Their computed velocity agrees with exact motion up to rounding
in this case. Semi-implicit Euler gives a convenient point to apply
contact impulses between velocity and pose updates, so start there.
It does not guarantee stable stiff constraints or stacks.

Position Verlet and velocity Verlet are useful for smooth conservative
dynamics. Velocity Verlet generally evaluates acceleration at both ends
of a step or reuses a prior evaluation. With contacts, there are abrupt
velocity changes and constraints to maintain. A position-based solver
can project positions to enforce constraints and infer velocity
afterward, with its own restitution, friction and compliance policy.
Use it as a later comparison with matched contact workloads if the
first sequential impulse prototype cannot meet stability and cost
targets. RK methods can improve smooth-trajectory accuracy through
multiple evaluations. They do not address discontinuous impacts or
tunneling by themselves. Require evidence before paying their added
cost.
[Glenn Fiedler, Integration Basics, 2004](https://gafferongames.com/post/integration_basics/) ·
[Hairer, Lubich and Wanner, Geometric numerical integration illustrated by the Störmer–Verlet method, Acta Numerica 12, 2003](https://doi.org/10.1017/S0962492902000144) ·
[Müller et al., Position Based Dynamics, JVCIR 18(2), 2007](https://doi.org/10.1016/j.jvcir.2007.01.005)

Propose one fixed step per `1/60` second as a starting setting and an
independent, headless `step()` operation. The application can feed
its measured update delta to a separate accumulator. Count each
elapsed nanosecond multiplied by 60 as an integer and consume
1,000,000,000 such units per tick. This schedules a rational 60 Hz
without rounding each tick to a whole number of nanoseconds. Use
`f64` seconds inside each numerical step. Cap catch-up at four ticks
per application update to bound headless and native work, discard
the excess whole ticks with an explicit counter, and retain
the fractional remainder. The policy can slow simulation against
wall time when overloaded and can yield different tick counts for
partitions that overload differently. Avoid adding a second silent
frame clamp. The existing native application already caps delivered
delta at 100 ms and skips missed update deadlines. Only elapsed
time actually delivered to the accumulator is accounted there. In
headless use, test long updates directly and advance by exact tick
counts when the caller does not want wall-time scheduling.

Keep previous and current poses for rendering and interpolate with
`alpha = remainder / one_tick`. For rotation use the shortest
wrapped angle arc for ordinary small inter-step angular motion,
or retain an unwrapped per-step angle when motion across large
angles needs a different policy. Interpolation intentionally displays
between completed poses and can lag authority by up to one tick.
Deliver gameplay commands with tick identities. A held input can
apply on each tick, while an input edge must be consumed once
even if the callback delivers zero or several ticks. Avoid resampling
events midway through a tick. For pause, consume no elapsed time
and display the current pose. Resume from the displayed pose with
interpolation history synchronized and the accumulator cleared.
A teleport updates the current and previous pose for that body in
place at a step boundary, invalidates contact/spatial cache entries
and defines whether velocities are preserved via the teleport command.
Scene activation or reset installs a fresh world, zero remainder,
fresh pose history and a new command/event epoch.
[Glenn Fiedler, Fix Your Timestep!, 2004](https://gafferongames.com/post/fix_your_timestep/) ·
[Engine update scheduling](ARCHITECTURE.md#game-loop-and-timing)

- **Controlled repeatability** means the same toolchain, machine,
  tick commands and stable ordering reproduce the same run.
- **Numerical stability** means quantities such as penetration and
  resting drift remain bounded for a specified fixture and duration.
- **Frame-partition independence** means equivalent elapsed time and
  tick-indexed commands yield the same ticks and states when no
  overload or pause boundary changes acceptance of time.
- **Cross-platform determinism** also requires decisions about
  floating-point evaluation, transcendental implementations, order
  of reductions and configuration. Fixed time alone cannot supply it.

## State ownership alternatives

Production ECS uses archetype rows and contiguous typed columns.
A typed query is suitable for sequential body integration. The
public `get` and `get_mut` validate the world identity, runtime
slot and generation. Multiple shared lookups coexist. Exclusive
`get_mut` borrows the World, so it provides one individual mutable
lookup at a time. A typed query grants access to several columns in
one row and does not expose disjoint mutable rows selected by entity
handles. Deferred structural commands explicitly flush outside
queries. A safe ECS pair pass can copy the numeric endpoints, compute
a result, and then write sequentially after preflight. Repeating it
for each constraint and iteration repeats entity/location, component
and column lookup. Neither a concurrent query nor an ECS-private
access API is needed to characterize the limitation.
[Production ECS query and mutation contracts](ECS_ARCHITECTURE.md#typed-query-api)

| Alternative | Advantages | Costs and correctness questions |
| --- | --- | --- |
| **A. ECS-native state.** Live pose, motion and collider descriptions in ECS. Physics iterates through the public API. | Dense integration for uniform archetypes, ordinary entity identities and ECS lifecycle, direct access for gameplay and scene reconstruction. | Every iterative row-pair solve needs safe repeated point lookups or a new ECS interface. Signatures may scatter active bodies. Collider child entities need explicit attach/detach, indexing and invalidation. Contact cache, proxies and islands still require specialized indexes. Structural flush must be outside solving and stale contacts must be reconciled. |
| **B. Dedicated world.** Physics owns authoritative runtime motion, colliders, caches and scratch. ECS stores links and selected read-only pose snapshots. | Solver can prepare indexed constraints over dense bodies and borrow disjoint endpoints safely. Independent collider lifecycles, static geometry, multiple colliders, broad-phase proxies, persistent contacts, islands and joints have explicit storage. Headless use and a future partition by islands stay possible. | A second runtime identity and synchronization boundary add storage and bookkeeping. ECS destruction, shape/pose edits, scene reload and renderer updates all need explicit coordination. Dense array layout and performance still need evidence. |
| **C. ECS authority between steps.** ECS stores live body state and a staged dense array is authoritative only within a step. Physics owns derived contacts/proxies. | Reuses ECS scene/lifecycle representation and keeps efficient per-pair updates inside a tick. It can be tested without changing ECS. | Gather/scatter, handle maps and temporary duplicate columns are required each tick or managed through dirty tracking. It needs a clear overwrite and failure policy for the staged solve. Collider multiplicity, static proxies, contacts and islands still cross ECS identity boundaries. Small sparse edits might avoid gather overhead with careful tracking, a hypothesis to measure. |

Recommend **B** for the first production design discussion. It fixes
ownership across tick, render and gameplay boundaries and lets contact
preparation reduce hot solver accesses to compact indices. Storage
can be specialized for small contiguous sets without requiring a
general ECS modification. A future dedicated solver can still have
ECS link components and derived render poses. This recommendation
depends on lifecycle and synchronization correctness as much as
pair-loop costs. The small access probe cannot establish whole-step
performance, layout savings or parallel speedup. Keep one
single-threaded implementation initially. Replay ordering, task
ownership and reduction rules would need a separate review before
parallel work.


## Proposed ownership, identity and API boundaries

009B.1 implements the authoritative world, opaque body and collider
handles, dense lifecycle, checked state editing, and one centered
collider per body. A bare dynamic body has an explicit inertia. A
centered attached shape derives inertia from body mass. Detailed
production semantics and the lifecycle baseline are documented in
the [production world contract](PHYSICS_WORLD.md). The simulation and
application integration sketches below remain proposals.

The application owns one `PhysicsWorld2d` per active physical scene,
beside its ECS `World`. The physics world is the only authority for
runtime position, angle, linear and angular velocity. Gameplay reads
poses from physics and uses explicit operations for forces, impulses,
kinematic commands, teleports and shape changes. An optional ECS render
pose is derived from completed physics snapshots. It cannot drive a
dynamic body. A kinematic command travels in the other direction
through a deliberate API. On a conflict, the physics pose wins and
the application publishes a fresh render snapshot. A visual local
offset or gameplay-only transform remains application data.
[Rapier simulation structures](https://rapier.rs/docs/user_guides/rust/simulation_structures/) ·
[Gamorama5000 scene ownership](SCENE_ARCHITECTURE.md#loading-ownership-and-activation)

Use distinct generational `BodyId` and `ColliderId` types scoped to a
physics world identity. Model their validation on the existing ECS
token, slot and generation contract. A stale slot cannot refer to a
new object after reuse. Keep dense solver indices private and valid
only during the step. A collider may attach to a body with a local
pose or, in a later slice, exist as static geometry with its own world
pose and no body. Store an optional application association on the
application side. Destroying a body removes its colliders and
invalidates attached constraints. Destroying a collider leaves the
body; mass-bearing collider changes require a mass recompute policy
before compound support. Initial production mass and inertia can be
supplied or computed for one centered circle or box per body. Reserve
the attachment boundary for multiple colliders without implementing
compound mass properties in the first slice.

A contact key identifies a canonical ordered pair of full collider
identities in one world. Cache entries also track the shape revision
and per-point features. Destruction, shape or local-pose replacement,
filter changes and teleports remove affected cached data and
invalidate or refresh broad-phase proxies. Collider edits update a
revision or explicitly purge old cached contacts. Handle a reused slot
as a new pair. Raw event records may contain retired IDs on an end
event. Use saved event metadata where necessary and allow live
lookup to fail. Keep runtime handles, revisions, proxy IDs and solver
indices outside scene files. Authored references are scene IDs
resolved during load; a reset builds fresh ECS and physics worlds.

Create, destroy, attach and edit only at a fixed-tick boundary under
exclusive access. The application translates ECS lifecycle changes
into physics commands and removes stale ECS-to-physics links; the
engine has no implicit synchronization hook. One concrete policy is
to apply ECS changes and reconcile removed links before stepping,
buffer events during stepping, then allow gameplay to enqueue
additional structural work for the next boundary. For a rejected
creation or edit, validate parameters and dependencies before
publishing links or mutating existing state. When promoting this
design, define allocation and numerical-error behavior before
exposing any transaction-like guarantee. The application can keep
the last published render snapshot when a step cannot provide a
new coherent one.

These signatures illustrate separation of roles. They are design
sketches subject to the owner approving the production assignments.

```rust,ignore
let mut physics = PhysicsWorld2d::new(PhysicsConfig2d {
    gravity: [0.0, -9.81],
    ..PhysicsConfig2d::default()
})?;
let body = physics.create_body(BodyDesc2d::dynamic(initial_pose, mass, inertia))?;
let collider = physics.attach_collider(body, ColliderDesc2d::circle(radius))?;

// Commands execute at a tick boundary. Headless callers can step directly.
physics.apply_force(body, force)?;
let report = physics.step()?;
let pose = physics.pose(body)?;
for event in report.events() {
    handle_physics_event(event);
}
```

Use a physics-specific 2D pose without visual scale or any window,
camera or renderer type. Keep the integration step usable without an
ECS or application loop. Start with step reports and read-only
post-step queries; establish their Rust borrowing and error contracts
in the relevant production slice. Future joints and sleeping islands
can use body and collider keys without exposing solver dense indices.

## Collision geometry and narrow phase

| Shape | Recommended path |
| --- | --- |
| Circle | Implement first. Compare center distance with summed radii, build witnesses on the center line and a one-point manifold. Use a canonical unit axis when centers coincide exactly. |
| Axis-aligned box | AABBs are central to the broad phase and useful analytical fixtures. Treat an axis-aligned rigid box as an oriented box at zero angle, so there is only one box shape contract. |
| Oriented box | Circle–box in box-local space uses a clamped closest point. For an interior center choose the nearest exit face, with a stable tie-break; a zero difference from the closest point alone cannot give a normal. Box–box uses face axes from both boxes for the separating axis test. Clip the incident edge against reference face side planes to retain up to two contact points. |
| Convex polygon | Later extension. Validate finite convex geometry and winding. SAT plus clipping generalizes face contacts. GJK can also supply intersection/distance for support-mapped convex shapes, and EPA can estimate a penetration direction and depth. A penetration result alone does not give a stable face manifold or feature IDs. |
| Capsule | Later. Closest points involving spine segments and radii extend the circle approach. Parallel spines and transitions between caps and sides need tests. |
| Compound shapes | Later. Support several attached convex colliders, derive aggregate mass properties, and handle self-pair suppression and overlapping subshapes deliberately. |
| Static segments and terrain | Later. Use ordered one-sided edges and account for adjacent edges, seams and ghost contacts. Use static boxes for initial ground and walls. |

The narrow phase returns a normal A-to-B and surface witness pairs
with signed separation. Canonical ordering comes from stable collider
handles, not contact array order. Dispatch can internally swap shapes
for a specialized routine, then swap witnesses and negate the normal on
return. Report the midpoint when a single world point is helpful.
Use shape feature identifiers, such as reference face and incident
edge/vertex, paired with stable point ordering and a tie rule for near
equal axes. Exact touching belongs to the geometric contact set
(`separation <= 0`), and tolerance-based proximity is separately
classified for solver persistence. A point cache matches feature
pairs on subsequent steps. A shape revision change discards those
matches. Near-zero edges, coincident centers and nearly parallel
axes must produce a documented fallback or rejection, never an
undefined normal.

For a circle A strictly inside box B, use the inward normal of
the selected exit face as the A-to-B normal. Body A receives
correction opposite that normal and moves toward the exit. Use
the circle witness along that normal and the corresponding box
face witness, so the penetration depth includes the circle radius.

A single point near the middle of a box face supplies less torque
information for an extended contact patch. Two spaced points can
balance force and torque on the box and resist rocking in a stack.
A one-point approximation can settle a simple symmetric fixture
while allowing noticeable angular error or jitter elsewhere.
Test one- and two-point behavior on the same boxes in 009A.3. Start
with two scalar normal rows and consider a coupled two-point solve
only if the observed stability improvement earns its complexity.
[Catto's box SAT and clipping slides, GDC 2006](https://box2d.org/files/ErinCatto_SequentialImpulses_GDC2006.pdf) ·
[Box2D collision guide](https://box2d.org/documentation/md_collision.html) ·
[Gilbert, Johnson and Keerthi, IEEE Journal of Robotics and Automation 4(2), 1988](https://web.eecs.umich.edu/~grizzle/GilbertFest/Gilbert%2858%29.pdf) ·
[Gino van den Bergen, Proximity Queries and Penetration Depth Computation on 3D Game Objects, GDC 2001](https://graphics.stanford.edu/courses/cs468-01-fall/Papers/van-den-bergen.pdf)

### 009A.1 research findings

The isolated kernels produce fixed-size, ordered manifolds and conservative,
outward-rounded AABBs. Canonical test identity and local features are separate.
For box containment, SAT uses the end-to-end translation rather than the
length of interval intersection. Reference-face clipping keeps two points
when supported by the incident edge. A finite SAT hit with no usable
manifold returns an explicit error. The runner confirmed all 10,000 exact
dyadic touches and found no disagreements outside its narrow comparison
band in 100,000 generated pairs. Near-boundary disagreements remain
visible in the evidence. The checked shape domain and tolerances are
candidates for future traces, with production adoption subject to review.
[Geometry contract, measurements and reproduction](PHYSICS_GEOMETRY.md)

## Broad-phase candidates

Use inclusive exact AABB overlap plus identical eligibility rules
for the small O(n²) oracle. Use the 009A.1 outward-rounded current-pose AABBs
and stable collider test IDs for each comparison. “Exact AABB overlap”
means an inclusive test of those bounds, independent of narrow-phase
contact. [009A.1 handoff contract](PHYSICS_GEOMETRY.md#reproduce-and-pass-the-contract-forward)

009A.2A establishes ordered proxy operations, deterministic recipes,
and the exhaustive reference. The experimental filter requires
different bodies and symmetric category masks. Solid pairs need a
dynamic collider. When either collider is a sensor, a kinematic
collider can also make a pair eligible. A fat proxy or grid can emit
extra internal proposals. The complete final output must exactly match
the exhaustive oracle, including touching bounds and unique canonical
collider IDs. Sensor events and production policy await later review.
[Broad-phase protocol, truth table and pilot evidence](PHYSICS_BROADPHASE_PROTOCOL.md)

| Candidate | Workloads and risks to test |
| --- | --- |
| Brute-force pairs | Minimal state and deterministic reference. Dense and sparse scenes both examine all unordered pairs of live proxies. Any future tuned brute-force measurement path should retain the straightforward oracle for correctness. |
| Uniform grid or spatial hash | Promising when collider sizes are comparable and dispersed. Dense buckets devolve to quadratic pair work. Large shapes span many cells. Test negative coordinates, safe cell-index range and a spill path for large objects that preserves all pairs. Rebuild and incremental churn variants have different retention costs. Pair deduplication is essential. |
| Sweep and prune | Sort extents on a chosen axis, test the other axis, and exploit coherence in endpoint order. Test fat clusters, projection crowding, teleports and insertion/removal of endpoints. Measure fresh sort against bounded incremental maintenance and use explicit min-before-max tie handling for touching intervals. Large coordinates still need finite endpoints and precision checks. |
| Dynamic AABB tree | A candidate where dynamic/static mixes, large size differences and sparse moving bodies matter. Fat bounds avoid some reinsertion. Bounds, balancing, moves, tree queries and rebuild policy add complexity. Track proxy inflation, updates, tall/degenerate trees, false candidates and memory after churn or dense overlap. |

009A.2B implements and pilots the grid and sweep candidates.
009A.2C implements and pilots an incrementally maintained dynamic
AABB tree with balanced topology, retained fat volumes and tight
final filtering.
009A.2D.0 verified an optional spatial median tree build. The frozen
009A.2D comparison recommends one dynamic AABB tree, with spatial bulk
construction when the initial collider set is available. Its steady
movement and large sampled results support that choice. Bulk startup,
incremental scene growth, memory and maintenance tails remain material
costs. 009B.2A adopts this tree as the approved production starting point.
Update teleported proxies from the new pose. Swept bounds for CCD
belong to a later experiment.
[Grid, sweep and tree candidates](PHYSICS_BROADPHASE_CANDIDATES.md) ·
[Tree construction comparison](PHYSICS_TREE_SPATIAL_QUALITY.md) ·
[Final broad-phase evaluation](PHYSICS_BROADPHASE_EVALUATION.md) ·
[Scott Le Grand, GPU Gems 3, chapter 32, 2007](https://developer.nvidia.com/gpugems/gpugems3/part-v-physics-simulation/chapter-32-broad-phase-collision-detection-cuda) ·
[Box2D 3.2 dynamic tree](https://box2d.org/documentation/group__tree.html)

## Contact response and simulation pipeline

009B.2A implements checked production geometry, the spatially
bulk-built dynamic AABB tree, deterministic pair ordering and
bounded manifold generation. The world can detect and publish
borrowed contact results without advancing time. 009B.2B adds headless
fixed stepping, warm-started scalar response and bounded correction,
with logical rollback on a failed step. The application still owns
decisions about when to request a tick. [Production collision detection](PHYSICS_COLLISION.md) ·
[Production simulation and baseline](PHYSICS_SIMULATION.md)

A frictionless pair impulse is a good first correctness fixture.
Resolving several pairs once, with independent corrections, can
invalidate an earlier constraint as another pair changes the same
body. In a resting stack, support needs to propagate from the floor
through interconnected contacts. A first serious solver should use
sequential impulses, a projected iterative method that visits
constraints in an explicit stable order. Solve row deltas against the
current velocities. Clamp the accumulated normal impulse to
nonnegative values, bound the tangent accumulation by friction and
apply only the difference. Tune budget and order on actual scenes,
starting an experiment with a fixed small budget such as 4 and 8
velocity sweeps. Publish iteration counts and residuals. Warm-start
with the prior matched impulse to help steady contacts converge.
Discard cache entries for invalid anchors, changed shapes, incompatible
normal/feature continuity or destroyed endpoints.

Prepare restitution from the pre-solve closing velocity, before
warm starting. Suppress bounces below a documented speed threshold
to reduce floor jitter. Start with a bounded separate position pass
to correct penetration beyond slop, without directly changing
physical velocities. Refresh separation from transformed anchors or
updated geometry within the agreed pass. Velocity bias approaches
are an alternative to test: if too aggressive they can cause
spurious bounce or inject energy. Position corrections can also change
potential energy even when velocities are unchanged. Audit drift,
penetration, jitter and energy under repeatable loads. Large mass
ratios and dense contact networks can converge slowly. Rotational
effective mass can be ill-conditioned for degenerate geometry.
CCD, sleeping, motors and joints belong in later experiments. Use
a separate sensor overlap path with no impulse rows.
[Catto, Iterative Dynamics with Temporal Coherence, 2005](https://box2d.org/files/ErinCatto_IterativeDynamics_GDC2005.pdf) ·
[Catto, Solver2D, February 2024](https://box2d.org/posts/2024/02/solver2d/)

```mermaid
flowchart TD
    A["Application tick boundary: apply validated commands"] --> B["Snapshot previous poses and integrate forces into velocities"]
    B --> C["Update collider bounds at current poses"]
    C --> D["Find, filter and canonically order candidate pairs"]
    D --> E["Generate manifolds and prepare indexed constraints"]
    E --> F["Warm start and solve velocity constraints"]
    F --> G["Advance dynamic and kinematic poses"]
    G --> H["Correct residual overlap with a bounded position pass"]
    H --> I["Refresh proxies, contact persistence and event buffers"]
    I --> J["Publish completed poses and events to application"]
    J --> K["Application renders and queues next-tick work"]
```

All stages between command intake and publication own data inside
the physics world. Constraint preparation resolves body keys once
into dense indices. A solver holds these indices under exclusive
step access while no lifecycle changes are permitted. Impulses precede
pose integration. Current-pose candidate discovery is discrete, and
a crossing that first occurs during pose integration may be detected
on the next step if overlap remains. Bounds refreshed after correction
make completed poses available to post-step queries. Define sensor
overlaps from a documented discrete sample at the completed pose and
diff against the previous set. Define solid begin/end from the solver's
sampled manifold set with tick tags. Delivery is after stepping.
Neither set promises continuous crossing events. Publish pose and
event snapshots only after the step's documented outcome. Command
queues and their order belong to the application boundary. Sort
normalized pair and feature keys before solving and event generation
so broad-phase bucket order cannot choose the numerical order.
[Box2D simulation stages](https://box2d.org/documentation/md_simulation.html) ·
[Box2D migration guide and post-step events](https://box2d.org/documentation/md_migration.html)

### 009A.3 research findings

The isolated solver verified single-point response, Coulomb friction,
cache invalidation, deterministic pair/feature order and a separate
bounded position pass. With two scalar points, warm starts and eight
velocity sweeps at 60 Hz, the measured flat floor and 2/5/10 aligned
stacks passed their preregistered targets. Cold eight lost layers in
the 5/10 stacks. The 20-stack collapsed even with sixteen sweeps,
and the mixed holdout remained active. The experiment recommends
eight velocity sweeps and three bounded position sweeps as the
production verification starting point, subject to owner approval.
Numerical failure behavior, integration budgets, 100:1 mass ratios
and long-lived contact networks remain open. The proposed solver
order is explicit irrespective of the broad phase used.
[Solver research and proposed production contract](PHYSICS_SOLVER.md)

## Scene and renderer integration

009B.3A implements the optional runtime owner, fixed-step scheduling,
explicit ECS association and completed-pose publication. The native
sandbox passes elapsed durations from the existing application loop
and draws the derived ECS state through the current camera. The scene
instantiation path now hands its staged ECS world and persistent binding
table to the runtime for physical construction in 009B.3B.1. 009B.3B.2
publishes successful pre-integration contact transitions and provides
current-pose point, exact-region and segment queries.
[Production runtime integration](PHYSICS_INTEGRATION.md)
[Authored physics scenes](PHYSICS_SCENES.md)
[Events and spatial queries](PHYSICS_INTERACTION.md)

An application codec can decode stable namespaced versioned
descriptions for body type, initial pose and velocities, mass and
inertia or density, gravity settings, collider shape and local pose,
material and layer/mask. Reuse persistent entity IDs for relationships
such as a collider that refers to its parent body. The codec resolves
the authored reference to the staged ECS entity and stores an owned
description. It does not issue physics commands or allocate GPU
objects. A physics integration step can validate the staged descriptions,
create bodies, attach and validate colliders, then bind the resulting
physics handles on the application side. Creation paths still work
for headless applications that never load JSON.

```mermaid
flowchart LR
    Doc["Authored scene and initial physics descriptions"] --> Stage["Staged SceneInstance with decoded descriptions"]
    Stage --> Validate["Application validates resources and cross-component rules"]
    Validate --> P["Fresh physics world and runtime links"]
    P --> Active["Activate both at a safe tick boundary"]
    Active --> View["Publish derived render poses and draw commands"]
```

On failure discard the staged ECS/physics pair and retain the active
scene and its resources. Reset or reload creates fresh physics state
and links together with the scene instance. Never persist runtime
handles, contact manifolds, effective masses, impulses, force
accumulators, dirty proxies, sleeping counters, pose interpolation
history or queued events as authored data. The application decides
which initial settings belong in the document. Render snapshots
contain the few derived values consumers need. A texture or camera
stays application-owned, and debug drawing is a consumer of read-only
physics geometry.
[Authored scene activation and sandbox precedent](SCENE_ARCHITECTURE.md#sandbox-scene-integration)


## Feasibility findings

The standalone Rust probes are in
[`investigations/physics-feasibility`](../investigations/physics-feasibility/main.rs).
They add no package dependencies. Probe B links the existing engine
library to call the public ECS. A and C use only the standard library.
All twelve focused tests passed. These are deliberately small probes,
with no production solver, broad-phase selection or cross-platform
determinism claim.

### A. Integration and clock

The test starts at height 5 m with vertical velocity 1.25 m/s and
gravity −9.81 m/s² for exactly 2 s. The analytical endpoint is
−12.12 m and −18.37 m/s. These are signed errors, rounded here.

| Physics rate | Explicit position m | Semi-implicit position m | Velocity error for both m/s |
| ---: | ---: | ---: | ---: |
| 30 Hz | +0.327000 | −0.327000 | −1.066e−14 |
| 60 Hz | +0.163500 | −0.163500 | −2.842e−14 |
| 120 Hz | +0.081750 | −0.081750 | +3.553e−14 |
| 240 Hz | +0.040875 | −0.040875 | +6.750e−14 |

The two first-order methods had equal absolute position error under
constant acceleration, with opposite signs. This validates the
fixture and favors no integrator on constant-acceleration accuracy
alone. The rationale for semi-implicit Euler comes from its simple
impulse boundary and its behavior on other systems in the cited
literature. Contact stability remains unmeasured here.

Uniform 30, 60 and 120 application frame partitions and an irregular
`[7,19,13,11]` ms partition repeated 20 times each delivered exactly
one second. All produced 60 physics ticks, no dropped ticks and a zero
remainder. The resulting state was identical in the same execution.
With the four-tick cap, the following sequences were observed.

| Delivered update | Ticks run | Whole ticks discarded | Remaining fraction of a tick |
| ---: | ---: | ---: | ---: |
| 8 ms | 0 | 0 | 0.48 |
| 100 ms | 4 | 2 | 0.48 |
| 250 ms | 4 | 11 | 0.48 |
| 9 ms | 1 | 0 | 0.02 |

The 250 ms input goes directly to the headless probe. The existing
native loop could have clamped it before an application sees it.
Separate assertions exercised the one-nanosecond transition across
the first tick and checked bounded behavior at `Duration::MAX`.

### B. Access pattern

The typed integration query visited two bodies in separate archetypes.
The shared reads and sequential exclusive writes preserved the
positions and yielded the planned axis velocities. For example, the
post-integration velocities `[2,3]` and `[5,−4]` became
`[2.375,2.125]` and `[4.625,−3.125]`. A stale second handle never
changed the still-live first body. Tests also covered slot reuse,
another World, a self-pair and a live entity missing the component.
A separate compile probe retained two exclusive World lookups for
different handles and confirmed the compiler's `E0499` rejection.

The optimized access run used 2,048 bodies in two populated ECS
archetypes and 2,048 deterministic pairs per sweep, with 910
cross-archetype pairs. Each trial ran 8 warm-up and 32 measured
sweeps on fresh state. That is 65,536 measured pairs per path per trial.
The ECS performs two typed reads and two validated typed writes per
pair. The dense array performs the matching arithmetic after one
checked `get_disjoint_mut` call with pre-resolved indices. The latter
excludes runtime identity-to-index preparation. Warm-up order was ECS
then dense in each trial, and five trials alternated measured path
order. Every body matched an independently accumulated
reference element by element, with bitwise equality for velocities.
The velocity-bit checksum was `ef03efdf1d502570`.

| Trial | Measured first | ECS ns/pair | Dense array ns/pair |
| ---: | --- | ---: | ---: |
| 1 | ECS | 66.577 | 1.118 |
| 2 | Dense | 64.355 | 0.998 |
| 3 | ECS | 74.281 | 1.027 |
| 4 | Dense | 67.372 | 1.006 |
| 5 | ECS | 61.697 | 1.028 |
| Median | — | 66.577 | 1.027 |

These observations came from one process on Windows x64 with an Intel
Core i9-12900KF and rustc 1.100.1, with inherited scheduling and
priority. The pair arithmetic, storage access and schedule are timed.
World construction, mapping, reference evaluation, full result scans
and printing are outside the measured interval. Indices versus runtime
IDs, storage layout and compiler context differ. Treat the result as
evidence that repeated public point access deserves attention, not as
an isolated measurement of identity checks, an ECS-wide performance
claim or a predicted physics speedup. The dedicated-world case still
needs to pay for constraint preparation and pose publication.
[Earlier point-access and code generation evidence](ECS_BASELINE.md#production-reproduction) ·
[ECS code generation investigation](ECS_CODEGEN.md)

### C. Circle geometry and frictionless impulse

Unit circles at center distances 3, 2, 1 and 0 m respectively gave no
contact, touching, −1 m separation, and −2 m separation with the
canonical +X fallback. Reversing a nondegenerate contact swaps witnesses
and reverses the normal. The isolated 2 kg and 1 kg example started at
`[3,1]` and `[−2,−1]` m/s, with initial momentum `[4,1]` kg·m/s
and kinetic energy 12.5 J. The normal is +X.

| Restitution | Normal impulse N·s | Final normal vA m/s | Final normal vB m/s | Final energy J |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 3.333333333333 | 1.333333333333 | 1.333333333333 | 4.166666666667 |
| 0.5 | 5.000000000000 | 0.500000000000 | 3.000000000000 | 6.250000000000 |
| 1 | 6.666666666667 | −0.333333333333 | 4.666666666667 | 12.500000000000 |

The tangent velocities and total momentum were preserved. Equal
masses exchanged normal velocities at restitution one. Separating
bodies received zero impulse. One immovable endpoint stayed fixed and
reflected the elastic dynamic case. The isolated numerical comparisons
used absolute tolerances of `1e−11` for free fall and `1e−12` for
bounded impulse invariants. This probe accepts known finite fixtures
and supplies no shape validation or runtime solver guarantee. The
directed, one-contact model does not exercise angular impulse,
friction, persistent manifolds or stacking.

### Reproduction

In PowerShell from the workspace root, obtain the existing release
engine library and its transitive link paths. The commands below use
the Windows verbose Cargo format observed in this checkout.

```powershell
$out = 'target/009a0'
New-Item -ItemType Directory -Force $out | Out-Null
cargo test --offline --locked --release -p gamorama5000-engine --doc -vv 2>&1 |
    ForEach-Object { $_.ToString() } | Set-Content "$out/engine-link.txt"
if ($LASTEXITCODE) { throw 'Engine preparation failed' }
$line = Get-Content "$out/engine-link.txt" |
    Where-Object { $_ -match 'rustdoc\.exe .*--test .*--extern gamorama5000_engine=' } |
    Select-Object -Last 1
$engine = [regex]::Match($line, '--extern gamorama5000_engine=(\S+\.rlib)').Groups[1].Value
if (!(Test-Path -LiteralPath $engine -PathType Leaf)) { throw 'Engine library not found' }
$search = foreach ($entry in [regex]::Matches($line, '-L ((?:dependency|native)=\S+)')) {
    '-L'
    $entry.Groups[1].Value
}
$src = 'investigations/physics-feasibility/main.rs'
$flags = @('--edition','2024','-C','opt-level=3','-D','warnings',
    '--extern',"gamorama5000_engine=$engine") + $search
rustfmt --edition 2024 --check $src
rustc @flags --test $src -o "$out/physics-tests.exe"
& "$out/physics-tests.exe" --nocapture
rustc @flags $src -o "$out/physics-report.exe"
& "$out/physics-report.exe"
```

The exact flags, raw test and report output and expected compile-fail
example are under `evidence/009a0/`. The direct source checks also ran
`clippy-driver` for the test and report binaries.

## Future correctness protocol

1. Freeze versioned deterministic fixtures and ordered tick commands.
   Record a seed and generator/version for generated fixtures. Include
   small analytical contact, free fall and impulse cases that can be
   checked independently. Keep fixtures usable headlessly with identical
   shapes and commands across candidates.
2. For finite AABBs and agreed filters, enumerate all unordered eligible
   pairs in the brute-force oracle. Compare the exact normalized
   candidate set at every audited step, with touching included.
   Separately count raw duplicates and false positives. Check exactly
   once delivery to the narrow phase after deduplication. Record any
   omitted or unexpected pair and the first failing tick.
3. Require exact identity, lifecycle, command ordering and membership
   results. Compare numerical geometry with stated absolute and
   relative tolerances derived from fixture scales. Assert finite state,
   unit normals, orientation and witness/separation consistency,
   immovability of static geometry and pair/feature ordering.
   Use analytical and metamorphic checks, including symmetry under
   nondegenerate swaps, translation and rotation.
4. Include coincident centers, nearly parallel edges, very small and
   very large shapes at supported ranges, large world offsets, dominant
   mass ratios, tight clusters, and many-body contact networks. Include
   a fast projectile that traverses a thin target and distinguish
   expected discrete misses from CCD acceptance later. Repeat spawn,
   detach, shape/filter change, teleport and destruction, including
   stale generation cases and cache invalidation.
5. Run long resting and stacking fixtures for recorded tick counts.
   Measure maximum and percentile penetration, rest speed, drift,
   angular jitter, contact churn and first instability tick. Check
   momentum and energy only where physically warranted. Inelastic
   impacts, friction, external drives and position corrections have
   different expected behavior from isolated elastic impacts.
6. Re-run a failing trace single-threaded using the exact configuration,
   starting revision and minimal seed or command prefix. Preserve the
   full captured input, first divergent state, normalized pair/event
   differences and both raw and minimized traces under the assignment's
   evidence directory. Keep reusable fixtures and harness code
   version-controlled.
   [Evidence preservation](EVIDENCE.md)

## Future performance research protocol

Correctness gates precede timed comparisons. Freeze each candidate's
configuration, the workloads and measurement boundaries before any
ranking. Record explicit baseline and chosen trade-offs. Use no
aggregate weights unless their interpretation and use are approved
before measuring. The ECS work shows that integration context can
change generated hot loops. Compare the same compiler, profile,
flags, target, adapter boundary and workload throughout.
[Prior controlled ECS evaluation](../experiments/ecs/EVALUATION_PLAN.md) ·
[ECS code generation](ECS_CODEGEN.md) ·
[Measurement conventions](BENCHMARKING.md)

- Cover small and moderate sparse, dense cluster, static-heavy,
  mixed-size, coherent motion, teleport and spawn/despawn traces.
  Candidates must see identical bodies, AABBs and commands in
  identical initial order. Apply the same budgets, including solver
  sweep counts and contact settings.
- Measure integration, bound/proxy maintenance, candidate generation
  and dedup/filtering, narrow phase, constraint preparation, velocity
  and position solve passes, synchronization, and complete steps.
  For ECS-based alternatives include snapshot gather/scatter and
  index preparation. Distinguish measurement overhead and export
  from timed work. Track sleep/CCD separately when present.
- Record dynamic/active, kinematic and static body counts, collider
  counts, proxy moves and reinserts, candidate and duplicate pair
  counts, contact points, constraints, solver iterations and
  structural changes. Record memory capacity, live and retained
  bytes, rebuild peaks where observable and warm-up allocation.
- Report p50, p95, p99 and maximum per-step/phase latency, sample
  counts and relevant throughput rates. Preserve individual outliers
  and failed attempts. Clearly flag timing or memory metrics that
  could not be obtained. Report the headless results before any
  native integration numbers.
- Use release builds, fixed warm-up and duration or sample counts,
  several runs and balanced or pre-randomized execution order.
  Capture OS, architecture, CPU, available processors, compiler and
  profile, scheduling controls, fixture/configuration hashes and
  commands. Keep interference and affinity comparable. For an
  outlier, rerun a preplanned paired diagnostic instead of silently
  discarding it. Publish raw measurements in evidence and keep
  reproduction instructions in the tracked report.

## Limits and open decisions

Local evidence establishes the candidate clock and analytical cases
under their tested conditions, verifies public ECS access, and
characterizes one small pair loop. It provides no tuned scale,
storage layout, solver budget, broad-phase winner, CCD guarantees,
large-world policy, cross-platform exactness or 3D implementation.
All production choices remain subject to approval. The owner should
review these decisions before the relevant follow-up proceeds.

- Dedicated physics authority and explicit ECS links, including
  which component changes or structural batches trigger link cleanup.
- Y-up units and render conversion, `f64` as the initial precision,
  and the supported size and mass domains for tests.
- 60 Hz initial timing, four-step overload cap and discarded-tick
  reporting, and eventual configurable step policy.
- Circle/box contact convention, broad-phase matrix size and
  acceptance metrics for angular drift, penetration and stability.
- Which kinematic, filtering, sensor and query features belong in
  the initial usable demonstration, and when to stage CCD, sleeping
  and joints.
- Snapshot and event semantics for removal, teleport, reuse and
  scene replacement. Agree on resource and error publication
  boundaries before adding them to public APIs.

## Proposed assignment sequence

| Assignment | Scope and acceptance evidence | Exclusions |
| --- | --- | --- |
| 009A.1 — collision geometry | Isolated circle, circle–box and oriented box–box routines, checked local/world transforms, conservative AABBs and deterministic feature keys. Analytical, independent and generated checks verified. [Results](PHYSICS_GEOMETRY.md#correctness-results) | Dynamics, production API, specialized general-convex support. |
| 009A.2A — broad-phase protocol | Completed isolated proxy contract, deterministic workloads, brute-force oracle, exact verifier and bounded reference observations. [Protocol](PHYSICS_BROADPHASE_PROTOCOL.md) | Optimized candidates and production policy. |
| 009A.2B — grid and sweep | Implemented isolated candidates, exact shared-trace validation, independent neighborhood audits, index integrity and bounded tuning pilots. | Dynamic tree, final evaluation and production selection. |
| 009A.2C — dynamic AABB tree | Implemented balanced fat-bound tree, full integrity checks, exact and sampled verification, bounded pilot tuning and startup reporting. | Final comparison and production selection. |
| 009A.2D.0 — tree spatial quality | Verified an opt-in median build against the original tree in matched pilot cases. | Final comparison and production selection. |
| 009A.2D — controlled comparison | Completed frozen desktop comparison with exact and sampled coverage, launch statistics, lifecycle costs and memory. Recommended the dynamic AABB tree adopted in 009B.2A. | Integration and solver. |
| 009A.3 — contact dynamics | Completed isolated semi-implicit stepping and sequential impulse measurements. Recommends 60 Hz, warm eight with two scalar points and three bounded position sweeps for initial verification. Tall stacks and high mass ratios remain limited. The proposal awaits review and owner approval. | Production code, CCD, sleeping, joints and multithreading. |
| 009B.1 — world and shape ownership | Implemented headless authoritative state, generational handles, centered shapes, checked edits, lifecycle invariants and a release baseline. See the [production world contract](PHYSICS_WORLD.md). | Step budget, collision pipeline, ECS and rendering integration. |
| 009B.2A — collision detection | Implemented production geometry, the approved dynamic tree, canonical and bounded candidates, and borrowed contacts. Verified against the historical geometry and an exhaustive pair oracle. [Contract and baseline](PHYSICS_COLLISION.md) | Time advancement, solver, contact persistence and events. |
| 009B.2B — contact stepping | Implemented and verified fixed stepping, canonical response and rollback. The floor and 2/5/10 stacks met their research thresholds. The mixed holdout remains active, and tall stacks and high mass ratios have known limits. | CCD, caching beyond validated scope, sleeping and joints. |
| 009B.3A — runtime integration | Optional ECS owner, bounded integer scheduling, latest-pose publication and a native physics sandbox. | Authored physics, collision events, spatial queries and interpolation. |
| 009B.3B.1 — authored physics | Stage physical bodies on existing authored scene entities, preserve persistent references, and expose checked live edits. | Collision and sensor events, spatial queries and interpolation. |
| 009B.3B.2 — gameplay interaction | Publish per-tick pair transitions and exact point, region and ray results through the authoritative runtime. | Swept shapes, CCD and the full interactive laboratory. |
| 009C — interactive laboratory | Implements spawning, selection, explicit repositioning, center-of-mass impulses, live solver controls, stress presets and bounded diagnostics. The initial 2D milestone is ready for owner review. | New collision algorithms, constraint-based dragging and 3D. |

[Interactive laboratory](PHYSICS_LAB.md)
| Later scoped extensions | Propose CCD with measured tunneling fixtures, sleeping/waking with island and reactivation tests, then joints with constraint residuals. Order and public APIs require separate review. | Unapproved production changes. |

## Source map

The mathematical relations above are standard rigid-body results.
Algorithms and examples from other engines inform trade-offs.
Feasibility tables are direct Gamorama5000 measurements. Stated
priorities, settings and performance expectations are proposals.

| Primary source | Specific use here |
| --- | --- |
| [David Baraff and Andrew Witkin course notes, SIGGRAPH 1997](https://www.cs.cmu.edu/~baraff/sigcourse/) | Rigid-body forces, momentum, torque and impulse mechanics. |
| [Glenn Fiedler, Integration Basics and Fix Your Timestep, 2004](https://gafferongames.com/post/integration_basics/) · [Timestep article](https://gafferongames.com/post/fix_your_timestep/) | Euler ordering, fixed time accumulation and interpolated render state. |
| [Hairer, Lubich and Wanner, Acta Numerica 2003](https://doi.org/10.1017/S0962492902000144) · [Müller et al., JVCIR 2007](https://doi.org/10.1016/j.jvcir.2007.01.005) | Smooth-dynamics Verlet and the contrasting position-based family. |
| [Erin Catto, GDC 2005](https://box2d.org/files/ErinCatto_IterativeDynamics_GDC2005.pdf) · [GDC 2006](https://box2d.org/files/ErinCatto_SequentialImpulses_GDC2006.pdf) · [Solver2D, 2024](https://box2d.org/posts/2024/02/solver2d/) | Cached contacts, warm starting, SAT/clipping, accumulated impulses and isolated iterative solver comparison. |
| [Box2D 3.2 simulation](https://box2d.org/documentation/md_simulation.html) · [Collision](https://box2d.org/documentation/md_collision.html) · [Dynamic tree](https://box2d.org/documentation/group__tree.html) | Body/shape distinction, discrete stages, manifolds, proxy storage and observable events. Current reference implementation, without a dependency. |
| [Rapier Rust rigid bodies](https://rapier.rs/docs/user_guides/rust/rigid_bodies/) · [Integration parameters](https://rapier.rs/docs/user_guides/rust/integration_parameters/) | Dedicated world and collider roles, kinematic behaviors and scale-sensitive settings. |
| [Scott Le Grand, GPU Gems 3, 2007](https://developer.nvidia.com/gpugems/gpugems3/part-v-physics-simulation/chapter-32-broad-phase-collision-detection-cuda) | Comparative broad-phase mechanisms and duplicate handling. Its GPU measurements do not transfer to our CPU design. |
| [Gilbert, Johnson and Keerthi, IEEE 1988](https://web.eecs.umich.edu/~grizzle/GilbertFest/Gilbert%2858%29.pdf) · [Gino van den Bergen, GDC 2001](https://graphics.stanford.edu/courses/cs468-01-fall/Papers/van-den-bergen.pdf) | Convex distance and later penetration techniques. |

