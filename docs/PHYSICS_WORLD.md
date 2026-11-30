# Production 2D physics world

## 009B.1 implementation contract

The headless `gamorama5000_engine::physics` module owns authoritative
state. `PhysicsWorld2d` is independent of ECS, application and rendering.
World creation issues a checked, nonrecycled runtime token. Opaque
`BodyId` and `ColliderId` carry that token and a separate typed
slot/generation identity. Handles are copyable and runtime-only. Lookups
reject foreign, stale and retired handles. Dense indices stay private.
Each type has a dense vector and a slot-to-row map. Reusable slot links
live inside vacant slots. Swap-removal repairs the moved row's mapping.
Releasing the last generation retires the slot without overflow.

Public descriptors are input values. The world validates constructors and
edits and exposes value snapshots for inspection and dense iteration.
Static bodies accept only a pose, kinematic bodies accept prescribed
velocities, and dynamic bodies accept initial velocity, mass and a bare
moment of inertia. The body kind is immutable. Dynamic configuration
can edit mass and bare inertia, and only dynamic bodies accept changes
to applied force and torque. The force/torque API sets a pair of values
that remain until explicitly overwritten. Simulation consumption is a
future contract. Teleport replaces pose as a discontinuity and preserves
velocity and force. It applies to all kinds and advances a checked
motion revision, including when the new pose equals the old pose.

One centered collider can attach to a body. Attachment rejects an
occupied body. Body, collider and center-of-mass origins coincide.
Collider removal leaves the body live. Body removal cascades to
its collider. A shape edit preserves collider identity and computes
the prospective inertia before editing either object. A sensor or
collision policy edit preserves shape and mass. Collision category
and mask use the research's `u16` bit fields. Zero is a valid empty
bit set. A new attachment after removal gets a new identity.

For a dynamic body with a collider, the effective inertia about its
center is `mass * radius² / 2` for a disk and
`mass * (half_x² + half_y²) / 3` for a uniform box. This applies
to sensor shapes too. A bare dynamic body uses its explicit bare
inertia. Detachment restores that inertia. Static and kinematic
bodies expose zero inverse mass and inertia. The body owns mass;
colliders carry no density or independent mass.

Use meters, seconds, kilograms, radians, Y-up and counterclockwise
rotation. The production validation domain matches the 009A.3 solver
input domain for poses, velocities, shapes, materials and attached
mass properties. Position components are within ±100,000 m and angles
within ±2π. Velocity components and angular velocity are within
±10,000 in their respective units. Force components and torque are within
±10⁸. Radius and half extents are in [0.005, 100] m, dynamic mass is
in [0.01, 10,000] kg, inertia is in [10⁻⁷, 10⁸] kg·m², friction is in
[0, 4] and restitution is in [0, 1]. Explicit bare inertia uses the
same interval as derived inertia. Values must be finite. Values outside
these ranges fail without clamping. Admissible input may still exceed
the solver's demonstrated stability capabilities.

Single edits validate handles and all prospective numeric properties
and revisions before mutation. Shape, collider policy, body mass and
teleport revisions advance with checked arithmetic. A no-op property
edit preserves its revision. Insertions preflight needed capacity.
Reservation failures may change capacity while preserving logical
objects, handles and relationships. Removal is allocation-free.
Reservations are additional counts, and there is no bulk-transaction
API. Dense row pairs can be borrowed internally through the checked
disjoint slice mechanism when the next assignment needs it.

Shapes carry the dimensions and centered pose convention needed for
the checked geometry. Direct geometry transfer, broad-phase proxy
construction and the fixed-step pipeline belong to 009B.2. The
research-recommended spatial tree and brute-force oracle remain
available in their isolated investigations.

## Public workflow

1. Create a world with `PhysicsWorld2d::new`. Optionally reserve additional
   body and collider capacity before loading a large set.
2. Create bodies using a `BodyDesc2d` with `BodyMode2d::Static`,
   `Kinematic` or `Dynamic`. Attach a circle or box with
   `ColliderDesc2d::new` and override its material, sensor or filter as needed.
3. Use `body`, `collider` or `bodies` to read snapshots. Access by handle
   takes constant-time slot resolution. The iterator visits dense rows
   and its order may change when a body is destroyed.
4. Use `teleport`, `set_velocity`, `set_force`, `set_mass` and
   `edit_collider` to change world state. For a material- or filter-only
   edit, obtain the current collider descriptor and replace the
   desired fields. One checked call publishes all descriptor changes.
5. Destroy the collider separately to keep the body, or destroy the
   body to remove both objects. A rejected operation preserves the
   existing handles, relationships and numeric state.

The [compiled public example](../crates/engine/src/physics/mod.rs)
creates a dynamic circle and static floor, sets an applied force,
teleports, inspects the resulting state and destroys both bodies.

Descriptors are ordinary copyable Rust values. Their type-specific
enum variants make contradictory static velocity or kinematic mass
settings unrepresentable at construction. Changing a returned snapshot
only changes that copy. Internally a generic dense store holds either
body or collider records. Its private checked disjoint borrow is
available to a future solver after it resolves the two body indices.

### Future step boundaries

Future geometry can construct a checked circle or oriented box from
the authoritative pose and dimensions. Future prepared constraints
can resolve opaque body IDs once and keep the private row indices
while the world is exclusively borrowed. Cache keys should include
full collider identities, shape and collider policy revisions,
body mass and discontinuous-motion revisions, and later contact
features. An attachment that changes inertia also changes the
collider identity. Collider replacement is expressed as one
in-place shape edit or as separate detach/attach operations when
a fresh identity is needed.

The module currently exposes no step, overlap query, synchronization,
event delivery or pose interpolation API. Ordinary state access and
editing use the current authoritative pose. Physics integration and
contact error publication remain for 009B.2. Body type conversion,
compound mass, offsets, and serialization require later design.

## Release lifecycle baseline

Run the headless benchmark from the repository root.

```powershell
cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_lifecycle
& target/release/examples/physics_lifecycle.exe 100000 collider reserved
```

The archived matrix used 1,000, 10,000 and 100,000 bodies, each with
bare-body and body-plus-collider paths, and growing and explicitly
reserved storage. Per scenario, three sequential fresh processes
each ran two warm-ups and five measured trials, using a new world
each trial. Scenario launch order was rotated across process repetitions.
The i9-12900KF Windows desktop (build 26300.9974) used verified
inherited affinity mask 0x1, the High Performance power plan, and a
10 MHz monotonic timer. The build used Cargo's default optimized
release profile with Rust 1.100.1 and LLVM 23.1.5 on x86-64 MSVC.
The logical CPU's core type, thermal conditions and clock frequency
changes were outside the measurement.

Statistics use the median of the three per-process medians. Each
archive launch also records sample count, min, mean, median and max.
The timer covers each named group of public API calls and its
handle traversal or capture. Per-trial scratch allocation, result
formatting and assertions outside the timed loops are excluded.
The measured loops use `black_box`; the harness checks lookup
results, inertia sums, counts and stale-handle outcomes. Reserve is
timed separately from writes to the newly reserved storage. Churn
replaces 10% of bodies while keeping population fixed, with cascade
removal and reattachment on the collider path. The collider path
detaches half the colliders and measures cascade destruction on the
other half.

| Objects | Create bodies only, growing / reserved (ms) | Attach colliders, growing / reserved (ms) |
| ---: | ---: | ---: |
| 1,000 | 0.0439 / 0.0199 | 0.0374 / 0.0298 |
| 10,000 | 0.6806 / 0.3282 | 0.4208 / 0.1748 |
| 100,000 | 6.5657 / 3.3546 | 4.3958 / 2.5778 |

At 100,000 on the reserved path, body-only valid lookup and public
dense snapshot iteration took 1.312 ms and 0.813 ms. Destroying and
then probing 100,000 stale bodies took 1.127 ms and 0.154 ms,
respectively. Collider lookup took 0.830 ms for 100,000 handles.
Detaching 50,000 colliders took 0.627 ms, stale lookup took 0.078 ms,
and 50,000 cascading body removals took 0.758 ms. Churn of 10,000
bodies took 0.273 ms bare and 0.549 ms attached. The full benchmark
summary preserves exact nanoseconds, operation counts and launch
median ranges. These are lifecycle costs and do not predict the
cost of a simulation step.

| 100,000 records of each indicated kind | Live dense bytes | Slot bytes | Growing reserved bytes | Explicitly reserved bytes |
| --- | ---: | ---: | ---: | ---: |
| Bodies | 13,600,000 | 1,200,000 | 19,398,656 | 14,800,000 |
| Colliders | 7,200,000 | 1,200,000 | 11,010,048 | 8,400,000 |

The measured layout uses 136 bytes per dense body record,
72 per dense collider record, and 12 per slot. These include runtime
metadata and padding for this toolchain. Reserved bytes are vector
capacities and exclude allocator overhead, stack memory and benchmark
handle lists. After destruction, dense live bytes fall to zero and
slots and capacity remain reusable. Dropping the world releases the
vectors. No public shrink or compaction operation was introduced.

The archived executable and manifest are under `evidence/009b1/`.
`raw/` contains the original output and per-process records.
`benchmark-summary.csv`, `launch-summary.csv`, `timing-samples.csv`
and `storage-samples.csv` contain the audited results. To resume the
original archive with the same executable, use
`powershell -NoProfile -ExecutionPolicy Bypass -File evidence/009b1/measure.ps1`.
This skips complete attempts. Run `python -B evidence/009b1/lifecycle.py audit`
to regenerate the summaries from the preserved logs.

If the measured binary is missing from `target/`, restore it from
`evidence/009b1/physics_lifecycle.exe` at its original path before
resuming or auditing the sealed campaign. A new build is a separate
benchmark identity unless the executable hash matches the manifest.

## Verification

Workspace formatting, locked offline compilation, strict Clippy and
release build passed. All-feature workspace tests and doctests reported
291 passed and six ignored. Feature-disabled engine debug and release
runs each reported 175 passed and four ignored. Eight physics tests
exercise numerical and lifecycle invariants, including a 4,000-operation
reference-model comparison. The public usage example and two expected
compile-failure tests passed. Protected-source, benchmark audit and
historical evidence checks passed.
