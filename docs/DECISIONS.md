# Decisions

Record significant approved architectural decisions here with their rationale.
Future proposals stay identified as such until approved.

## Approved direction

### General-purpose engine with 2D first

Support both 2D and 3D across game genres. Start with 2D to establish the
runtime while keeping the initial scope manageable.

### Windows first with cross-platform compatibility where practical

Use Windows as the initial development platform. Preserve portability where
practical to leave room for additional platform support.

### Engine-owned systems

Build the project's rendering, entity component, physics, scene, asset, and
editor systems in this project. This keeps core behavior under the project's
control. Consider low-level libraries where they can support those systems,
subject to explicit dependency approval.

### Reusable runtime with a separate development application

Use a Cargo workspace containing a reusable engine library and a sandbox
executable. Give the sandbox a local dependency on the engine so it can test
engine features through the library's public interface. Reserve the editor for
a later milestone and preserve the ability to run games independently of it.

### Foundation without external dependencies

Assignment 001 used Rust's standard library and the local engine crate. A
minimal scaffold validated the library and executable boundary before the
project chose dependencies for later milestones.

### Winit for window management and the application lifecycle

Assignment 002 approves winit as the engine's direct external dependency for
native window creation and event dispatch. The initial implementation uses
winit 0.30.13, which provides a portable windowing layer for the Windows-first
project. Its types stay internal to the engine, so applications can configure
and run a window through the engine API with the engine as their only direct
project dependency.

### Engine-managed update timing

Assignment 003 adds a paced update loop to the existing window lifecycle.
The engine schedules callbacks and supplies elapsed time so applications can
update their state through the public engine API. This uses the existing
window dependency and standard Rust time types.

### Engine-owned gameplay input

Assignment 004 adds keyboard and mouse state through the update callback.
Engine-defined key and mouse button types keep the sandbox and other callers
independent of native event types. Input uses the existing window dependency.

### Wgpu and WGSL for the first GPU draw

Assignment 005 approves wgpu 30.0.2 for native graphics and pollster 1.0.3 to
wait for asynchronous initialization. Wgpu provides portable access to drivers
and surfaces. The engine owns the pipeline and writes the shader in WGSL.
Pollster bridges the GPU setup calls into the existing synchronous event loop.
Both dependencies belong to the engine.
[wgpu API](https://docs.rs/wgpu/30.0.2/wgpu/) · [pollster API](https://docs.rs/pollster/1.0.3/pollster/)

### Engine-defined 2D drawing

Assignment 006 adds an engine-owned interface for setting a clear color and
submitting filled rectangles and triangles during the update callback. Logical
client coordinates align with input and preserve the size of a shape across
resizes. GPU resources and presentation belong to the renderer, and the sandbox
defines the particular geometry and movement in its scene.

### Extended 2D primitives

Assignment 006B adds filled circles, inward circle and rectangle outlines, and
centered lines with flat caps. The drawing module triangulates these through
the retained command and batching path, keeping graphics resources independent
of individual shapes.

### Rendering measurements before optimization

Assignment 006C adds reproducible CPU and native window benchmarks for the
existing 2D renderer. Measuring the current geometry, upload, and presentation
paths provides a baseline for evaluating later renderer proposals.

## Foundation implementation choices

Use a virtual workspace, Rust edition 2024, and Cargo resolver version 3. The
virtual manifest keeps package responsibilities in the two member manifests.
Resolver version 3 matches the selected Rust edition.

## Window lifecycle implementation choices

The engine owns one resizable native window and requests its initial client
size in logical pixels so the operating system can apply display scaling. The
public API takes the window configuration and returns an engine error on
failure, which keeps event handling and platform details inside the engine
while the lifecycle is small.

## Timing implementation choices

Target 60 updates per second and wait for the next deadline or window event to
limit CPU usage between updates. Use a monotonic clock and measure variable
elapsed time because timer precision and callback work can affect when an
update starts. Advance from the existing deadline to limit drift, then skip
missed updates when the application falls behind so it can return promptly to
processing window events. Cap the delivered delta at 100 ms to limit the
effect of a single long pause on application state.

## Input implementation choices

Translate native input in the application integration and keep state handling
in a dedicated module. This lets tests exercise state transitions without a
native window. Use physical key positions so a keyboard layout change keeps
gameplay controls in the same locations. Accumulate presses and releases until
the update callback returns so a short tap remains visible to the application.
Record releases for all held controls when focus is lost so releases that
happen elsewhere do not leave controls stuck.

Represent the cursor in logical client coordinates to match the window size
units. Invalidate the cached position on window geometry changes and wait for
a fresh position from the operating system. Keep input event processing
separate from update scheduling so input does not change update cadence.

## Graphics implementation choices

Share ownership of the native window with the surface using `Arc<Window>` so
the surface can hold its window handle through the safe wgpu API. Use physical
client dimensions for the surface and pause drawing when its dimensions are
zero or the window is minimized or occluded.

Retain logical geometry after the callback so a native redraw can project it
with the current viewport. Use one reusable vertex stream and preserve
submission order so translucent geometry composites predictably. Use
linear-light colors and source-over blending, with an sRGB surface preferred
for output encoding.

Request a redraw after each drawable update and on window changes that need a
repaint. Keep presentation on the native redraw path so the update scheduler
and input lifecycle keep their timing. Pace temporary acquisition failures
with ordinary redraw scheduling so a healthy device can continue after a
temporary failure. Return fatal graphics errors to the caller.

## Primitive geometry choices

Choose a circle's segment count from a 0.25-logical-pixel chord-error target,
bounded to 8–256 segments. This scales geometry with radius and puts a bound on
CPU and vertex cost per circle. Reuse the first ring points to close the final
segment. Partition strokes into triangles with disjoint interiors to preserve
source-over blending at shared edges. The supplied boundaries remain the
outer bounds of outlined shapes, and line thickness is centered on its path.

## Benchmark implementation choices

Keep measurement behind the engine's `profiling` feature and workload and
report logic in a separate executable. Share production geometry and encoding
code so CPU tests exercise the same work as native frames. Bound stored
samples, separate warm-up from measurement, and report the actual elapsed
measurement window. Record presentation counts alongside CPU timings so
window pacing and draw cost can be examined separately. Export labeled summary
rows to CSV for comparisons using standard tools. [Benchmark methodology](BENCHMARKING.md)

## Measured CPU rendering improvements

Assignment 006C.1 retains reusable packed vertex records and a per-drawing
circle direction cache following independent release benchmarks. The records
allow the encoder to append one complete vertex at a time and expose a byte
slice through safe array flattening. The GPU vertex layout stays 24 bytes in
the original component order. Choose lazy, bounded direction storage indexed by
segment count. This avoids paying for unused counts and shares the same
directions between fills and outlines. No global state or synchronization is
needed. The renderer and CPU benchmark use the same geometry and encoder.
[Measured comparisons and trade-offs](BENCHMARKING.md#assignment-006c1-experiment-results)

Distinguish planned benchmark termination from sample usability and validity
for controlled comparisons. Native comparisons require measured updates and
presentations and an uninterrupted run. The 60 Hz target is a performance
reference. Slow runs still contribute data.

## 2D object transforms and camera

Assignment 006D uses similarity transforms with `f64` coefficients and
positive uniform scale. Composition applies the child first. The representation
supports inversion and displacement transforms while keeping circles round.
Store each distinct consecutive drawing state alongside the retained command
stream. Redraw resolves the camera against the current logical viewport.
Shared CPU tessellation projects four rectangle corners when transformed and
chooses circle quality from the effective screen radius. A static projection
path keeps the ordinary two-corner rectangle and legacy pixel calculations.
Input remains in logical client coordinates so applications choose how to
interpret a cursor through a camera.

## Immutable textures and sprite batches

Assignment 006E registers textures during startup. The renderer owns
application-lifetime resources and returns opaque handles, so retained
commands can keep referring to the same textures through surface changes.
Use sRGB RGBA8 textures, shared nearest and linear clamp samplers, and
straight-alpha tint with source-over blending.

Separate the sprite and primitive vertex streams and group adjacent
compatible commands in submission order. Texture selection controls the
binding. Source rectangles, transforms and colors only affect the vertex
data. Keep the primitive-only path at one draw and measure texture uploads
separately from per-frame vertex uploads.

## ECS experiment protocol 2

Assignment 007A.3A keeps the existing protocol as the default and adds
an explicit protocol 2 for new measurements. Each timed sample remains
one scenario step. The expanded workload recipes run through the shared
contract and native kernels. Final-state replay and the retention
diagnostic run outside timed sections. Explicit verification bounds
control resource use while documenting the comparisons that ran.
The Windows runner records process affinity before releasing a child
to run and keeps raw observations for review.
[ECS comparison protocol 2](../experiments/ecs/PROTOCOL_V2.md)

## Production ECS storage direction

The owner approved archetype storage as the starting direction after the
controlled 007A.3B comparison. Dense aligned queries and their measured
simulation advantage support this choice. The results also identify costs
in structural edits, point access, and storage after contraction.
[Controlled evaluation](../experiments/ecs/EVALUATION_RESULTS.md)

## Production ECS architecture and foundation

The owner approved the 007B.0 architecture for staged implementation.
Archetypes will use sorted runtime component IDs, hash-based lookup and
erased owners of typed vectors. Use closure-based queries and an explicit
FIFO structural command boundary. Keep table allocations initially.
Detach values before destruction, with whole-world correctness tests
required when storage is implemented.

007B.1 establishes a checked token per world and a generational slot
allocator that retires exhausted slots. The public entity carries the
token for foreign-world rejection. Dense table identities can remain
compact. Use a blanket `Component: Any + Send + Sync` bound and private,
world-local registration IDs. Fallible collection reservations precede
logical mutation. An exclusive prepared operation commits the private
allocator change. These guarantees cover supported reservation errors.
The public world creates identity and registers types.

007B.2 attaches typed column factories and stores canonical sorted vectors
of component IDs in the hash index. The world seals spawn bundles to tuples
of arities zero through eight, preflights structural operations, and keeps
table capacities after contraction. Despawn invalidates identity and
repairs all live rows before invoking destructors. Pending values remain
owned by detached scratch if a destructor panics. Structural operations
drain that scratch before preparing their own changes.

007B.3 adds sealed query tuples for one through eight shared or exclusive
accesses. Use closure-based iteration so the compiler can constrain each
row reference to its callback and keep structural mutation behind the
world borrow. Reject repeated types before traversing any table. Fixed-size
metadata and checked disjoint column borrowing let the engine bind
multiple writes in safe Rust. Bind component types before the row loop
and use typed slice iteration so the per-row path can be monomorphized.
Caching, filters and scheduling are follow-up designs.

007B.4 uses an application-owned FIFO queue and explicit flush. The queue
owns inputs, enabling enqueue from either shared or exclusive callbacks.
Execution reuses World operations to preserve validation, preflight and
destructor guarantees. Flush reserves ordered outcomes up front and
removes each command before execution so unwinding preserves the
unexecuted suffix. Reports classify effects and discard displaced values.

007B.5 keeps simulation and component definitions in the sandbox and
connects them to the existing update and drawing APIs. Its headless
measurements exercise the same simulation function as the native mode.
World diagnostics derive a storage snapshot on demand, so observation
adds no work to ordinary query or mutation paths.
[Production ECS architecture](ECS_ARCHITECTURE.md)

## Authored scenes

The owner approved scene-local nonzero 32-bit IDs, a persisted
high-water mark, one world per instance, staged reconstruction and
explicit activation. Components opt into stable namespaced codecs
with schema versions separate from the document format version.
The initial runtime loading policy is strict version 1. Saving
focuses on the authored document. JSON is the version-1 authored file
format. Serialization dependencies stay separate from the ECS.

008B.1 implements the document model with ordered vectors and fixed
per-document limits. That enables deterministic edits and export
ordering without a duplicate index.

008B.2 uses a separate key-sorted codec registry. An owned `Fn`
decoder receives a shared payload and read-only entity resolver.
The registry rejects the reserved `gamorama5000` namespace for
application registrations, preflights exact schema versions and
inserts through the public typed World API. Authored-document saving
keeps runtime encoders outside this registry's initial scope.

008B.3 implements staged instantiation into a fresh World. A sorted
binding vector follows canonical document order, keeps storage
proportional to authored entity count and supports binary-search
reference resolution. All empty entities are spawned before the
first decode, enabling cyclic references without recursive loading.
The loader reuses typed insertion and phase-specific errors. Returned
construction failures discard staging, and applications choose when to
activate the completed instance. Typed insertion retains intermediate
archetypes, as observed in the headless release fixtures.

008B.4 uses the owner-approved exact Serde 1.0.229 and serde_json
1.0.154 releases under the optional `scene-json` feature. The
explicit standard-library features and serde_json's `float_roundtrip`
meet the I/O and numeric fidelity requirements without derive.
Custom visitors check decoded duplicate names and reject excess
records before decoding them. Saving borrows authored data, orders
keys, enforces output bounds and publishes through a single rename
after syncing a temporary file. The adapter rejects additive
`arbitrary_precision` to preserve the number/object distinction.

008B.5 opts the sandbox into the JSON feature. The arena uses app-defined
codec schemas and a fixed visual key catalog. The sandbox owns
activation, validation, camera, pause and rendering resources. Reset
reconstructs from accepted authored data, reload stages a new source,
and save writes the accepted document to a separate output. These
operations preserve the engine contracts and make the replacement
boundary visible in one application.
[Scene architecture](SCENE_ARCHITECTURE.md)

## 2D physics research

For isolated research, the owner approved a dedicated authoritative
physics world, independent body and collider identities, and explicit
application-owned ECS synchronization. This keeps simulation state
and ticking independent of application storage and render cadence.
The approved starting direction uses Y-up SI units, CCW radians,
`f64`, circles and oriented boxes. Later experiments can evaluate
semi-implicit Euler, a configurable 60 Hz frequency with a four-tick
catch-up default, and sequential contact impulses. Those choices
bound the experiment and give it an explicit numerical starting point.
The tested geometry contract, final numerical tolerances, supported
scale ranges, broad phase, solver settings and production APIs remain
subject to review.
[Physics architecture](PHYSICS_ARCHITECTURE.md) ·
[Collision geometry results](PHYSICS_GEOMETRY.md)

009B.1 gives the production physics world independent, runtime-only
body and collider handles. Dense rows support solver preparation
without exposing row indices. A checked swap-remove repairs handle
resolution and retired generations cannot be reused. The first
ownership model is one centered collider per body. Dynamic bodies
store explicit bare inertia and use shape-derived inertia while
attached. This keeps attach, edit and detach coherent while leaving
compound ownership for a future decision.
[Production world and lifecycle](PHYSICS_WORLD.md)

009B.2A adopts the dynamic AABB tree with spatial median bulk
construction, 0.10 m absolute padding and 0.05 relative padding.
Checked shapes and bounds are derived from authoritative centered
colliders. Complete sorted candidates and manifolds borrow world-owned
buffers. Deterministic work caps fail the pass before publishing a
partial result. Brute force remains an independent verification path.
[Production collision detection](PHYSICS_COLLISION.md)

009B.2B adopts the owner-approved starting configuration of 60 Hz,
warm starting, two scalar contact points, eight velocity sweeps and
three bounded position sweeps. The production world advances one
fixed interval per request and owns a checked tick. A compact physical
snapshot makes numerical and budget errors recoverable while leaving
identity allocators in place. Solver state uses dense indices for one
exclusive step and full local generations with revision and geometric
continuity checks across steps. Changed external velocities are treated
as discontinuities. The default passes the ordinary resting and
2/5/10-stack targets. Tall stacks, extreme ratios and mixed networks
limit the initial supported stability claim. [Production simulation](PHYSICS_SIMULATION.md) ·
[Solver evidence](PHYSICS_SOLVER.md)

009B.3A implements an optional runtime that owns the ECS world, physics
world and association registry. Full generational handles preserve the
identity boundary. Reconciliation coordinates destruction and checks
presentation membership before stepping. An integer accumulator consumes
application durations with a four-tick default budget and explicit
discarded work. A fixed-tick callback controls velocity and force, and
presentation publishes the latest committed poses after catch-up, even
after partial success. [Production runtime integration](PHYSICS_INTEGRATION.md)

009B.3B.1 uses the existing versioned scene records and app reference
resolver, with the engine-owned `gamorama5000.physics_body2d` schema.
It adopts the staged World and authored mapping before constructing
physics and uses the existing binding registry. This keeps reference
resolution and gameplay identity intact. The retained authored
document stays separate from live state. A synced, no-overwrite authored
save is available on filesystems with hard links. [Authored physics scenes](PHYSICS_SCENES.md)

009B.3B.2 stages opt-in contact events from solver-input manifolds and
commits them with the successful tick. Runtime catch-up retains a batch
per successful tick. Spatial queries synchronize the same derived
dynamic tree and test current exact shapes without generating global
pairs. These choices preserve numerical ownership and keep contact
observations distinct from current-pose queries.
[Events and spatial queries](PHYSICS_INTERACTION.md)

009C implements the laboratory entirely through the existing runtime
and renderer. Positioning uses explicit teleports. Center-of-mass
impulses use validated velocity edits, and live iteration edits retain
the scheduler frequency and clear only warm-start impulses. Bounded
deterministic sandbox presets distinguish contact load from separated
geometry. [Interactive laboratory](PHYSICS_LAB.md)

010B.1 adopts bounded synchronous asset loading and a type-specific,
owner-checked PNG cache. Existing texture APIs retain application-lifetime
GPU ownership and generated RGBA8 registration. Logical authored paths
stay separate from transient handles. The owner approved optional PNG
0.18.1 with default features disabled. The dependency policy and audit
distinguish permissible SPDX choices from required follow-up.
[Asset management](ASSET_MANAGEMENT.md) ? [License policy](DEPENDENCY_LICENSING.md)

010B.2 implements the audio asset and voice boundary proposed in 010A.0.
One `AudioSystem` owns the sound records, voice records and backend. Shared
immutable PCM is charged through the final backend reference. Per-voice
reclamation witnesses distinguish backend object destruction from transport
state. Native sessions use a single permit and bounded closing slot so even
ordinary `Drop` can retain protected memory through an unconfirmed exit.
The owner approved the exact Kira 0.12.6 lifecycle patch after isolated
feasibility verification. Optional Symphonia 0.6.1 handles WAV and Ogg
Vorbis, with the existing asset path checks. The owner scoped MPL approval
to the eight resolved Symphonia packages and `triple_buffer` 9.0.1, subject
to corresponding source and notices. [Production audio](AUDIO.md) ·
[Dependency licensing](DEPENDENCY_LICENSING.md)

010B.3 uses fixed effects and music child tracks so independent group
levels and mutes preserve the existing 30/2 admission limits. The master
has no direct voices. The backend owner keeps both child-track handles
through confirmed shutdown. Positional gain and stereo pan are calculated
from caller-supplied world coordinates and the original base gain.
Applications own scene loops, global music and event deduplication.
The reviewed backend and its dependencies remain pinned. Stream errors
stay diagnostic because the available backend interface cannot confirm
runtime worker liveness. [Production audio](AUDIO.md)

010C implements a sandbox laboratory and a read-only per-class voice
occupancy query backed by admission records. The production positional
defaults remain in use while direction-based and near-centered models
are available for controlled listening in the laboratory.
[Audio laboratory](AUDIO_LAB.md)

010C.1 adopts the exact approved incremental Kira health patch so the
engine can distinguish temporary unavailability from typed worker
completion. New native admissions use a fresh Running snapshot with a
live initialized witness. Terminal teardown preserves live assets and
mix settings after both completion and renderer release are confirmed.
Existing restart and idle behavior remain in effect. [Native health](AUDIO_BACKEND_HEALTH.md)

## 011B viewport mapping

The approved presentation foundation uses one immutable, platform-neutral
viewport mapping for forward projection and inverse picking. Legacy logical,
fixed-aspect fit and fixed height share the existing camera math. Picking
distinguishes content, bars, outside and unavailable. Continuous half-open
bounds determine pixel-center coverage. Window metrics and presentation frame
identity are separate values so a camera change can identify a new frame
without a resize. Native integration and resource policies require their own
review. [Viewport mapping](VIEWPORT_MAPPING.md)

## 011C.1 native presentation

Configured presentation uses one world camera and an independent logical
overlay in a single surface pass. A validated continuous viewport and
pixel-center scissor come from the same immutable mapping. The last successful
mapping is published with separate metrics and frame identities. Layers retain
shape/sprite order and reuse renderer-owned resources. The original entry
points retain their original drawing semantics.
[Native viewport presentation](NATIVE_VIEWPORT_PRESENTATION.md)

## 011C.2 event-time picking

Configured presentation owns the live pointer and the bounded button queue
alongside its published snapshot. Each transition carries its own snapshot
because camera and policy can change within one metrics generation. A
latest-only view or a metrics-generation lookup would lose that distinction.
The first 64 transitions survive until the update completes and overflow is
explicit. This keeps legacy input state independent and avoids frame-history
storage and per-event allocations.
[Presentation-aware pointer input](NATIVE_VIEWPORT_PRESENTATION.md#presentation-aware-pointer-input)

## 011D.2A.2 opt-in CPU text

The owner approved Swash 0.2.10 with `std` and `render`, disabled default
features, and the exact six new packages. Keep `text` opt-in. Use the
engine asset reader for bounded access and keep backend types private.
The catalog accepts bounded single-face static TrueType assets, assigns
process-stable owner/slot handles and gives immutable layouts shared
faces with stable backend keys. Shape Latin runs into a single retained
representation for both measurement and later rendering. This preserves
logical positions across anchor, transform and future DPI changes.

Apply the version-specific Unicode data exception only to the approved
Swash package revision. Keep the approved static Noto Sans Regular
fixture unmodified with its own OFL notice. Text rendering and UI have
separate review milestones. [Text contract](TEXT_CORE.md) ·
[Licensing and provenance](DEPENDENCY_LICENSING.md#011d2a2-text-dependencies)

## 011D.2B bounded renderer preparation

The assignment authorizes a renderer-owned append-only glyph cache with
stable placements and a logical layout independent of physical ppem.
This keeps catalog and retained-command ownership independent of GPU
resources and bounds cold work per redraw. Following intermediate approval,
native configured presentation uses the existing surface pass and textured
vertex format, with private R8 coverage resources and a dedicated fragment
entry point. [Limits and admission policy](TEXT_RENDERING_ARCHITECTURE.md#011d2b-implementation)

## 011D.3 application-owned minimal UI

Reuse the optional text feature and configured overlay. Register bounded
logical rectangles in visual order, then resolve all pointer events once
on application-owned state. This preserves capture and modal routing
without coupling UI policy to rendering, input state or game simulation.
Require a newer presentation after changes to the interaction layout.
[UI contract](NATIVE_UI.md)

## 011E fixed-resolution world rendering

Configured presentation can opt into one opaque fixed RGBA8 sRGB world
attachment. Direct remains the default. The world pass and native overlay
share ordered draw preparation and one glyph cache. Continuous and integer
fit publish the actual displayed destination for picking. The 128 MiB raw
payload cap includes a candidate or one retired attachment, charged through
observed queue completion. [Native offscreen contract](OFFSCREEN_WORLD_RENDERING.md)

## 011F presentation-only fixed-step interpolation

The approved runtime adapter captures pose pairs after each committed tick
and aligns bounded optional storage with the existing binding registry.
Latest committed poses remain the default. The opt-in redraw callback
rebuilds commands from read-only application state while updates retain
ownership of physics, input, UI resolution and event delivery. Interpolation
uses admitted scheduler time and holds phase between admissions so rendering
cannot double-count elapsed time or sample an uncommitted pose.
[Implemented contract](RENDER_INTERPOLATION.md)

## 011F.4 support-conditioned restitution

Integrate the approved 011F.3 variant B. A positive target on a two-point
manifold can be suppressed when another row has valid retained support and
the projected gravity kick alone crosses the existing 1 m/s threshold.
Keep the scalar solver's order and material rules. Store a zero-target flag
with each warm-start entry so support and impulses have the same lifetime
and revision checks. Classify during matching to reuse the existing lookup,
and recompute the closing speed before warm impulses to keep prepared-row
storage unchanged. [Simulation contract](PHYSICS_SIMULATION.md)

## 011G.1 configurable native world panel

The application selects a single physical client rectangle through the
configured frame or draw interface. A missing selection uses the full
client. Use one validated mapping for the Direct viewport, Fixed composite
destination and published pointer transform. Keep native overlay layout
independent of the world panel. Destination changes reuse compatible
fixed-size attachments and leave historical snapshots intact.
[Native viewport contract](NATIVE_VIEWPORT_PRESENTATION.md#application-defined-world-panel)

## Physics restitution settings and gameplay impulses

Store the restitution rule with the world's fixed-step simulation state
and expose it through a typed getter and setter. The world already owns
the solver and its warm-start cache. The solver reads one rule for all
contacts in a tick. Maximum preserves the established result. A rule
change clears warm-start entries, including retained support evidence.
The existing `StepConfig2d`, collider descriptors and version 1 scene data
retain their layouts and meanings.

Per-material rules would require policy metadata on each collider and a
priority rule when colliders disagree. Pair overrides would require
stable material identities and a pair table. The current engine stores
validated coefficient values directly on colliders. The world setting
fits that model and meets the demonstrated use case. Friction stays
geometric-mean, which preserves the zero-friction property and previously
tuned surfaces. The same world scope could accommodate a separately
approved friction rule if a use case emerges.

Expose immediate impulses on the world and its existing restricted tick
inputs. Publish changed velocities through the normal validation and
motion-revision path. This gives contact caches the same invalidation
semantics as a gameplay velocity edit and keeps scene, ECS and solver
ownership boundaries intact.
[Public behavior and examples](PHYSICS_MATERIALS_AND_IMPULSES.md)

## Current-geometry queries and detailed contact delivery

Keep the established point, region and segment API compatible. The
additive typed API shares the production AABB tree, lazy synchronization,
filtering and stable collider order. Overlap tests use checked primitive
geometry and the solver's projection and rectangle-frame helpers.
Fixed-orientation casts use analytic entry intervals for circles, rounded
rectangles and boxes. A separate index would duplicate geometry refresh
and create a second freshness contract. An exhaustive scan would give
up existing sparse-scene pruning. Temporary colliders would add lifetime
effects to queries and interact with existing simulation policy.

Publish detailed contacts as an independent opt-in history. Capture
pre-solve motion before warm starting and copy final velocity impulses
after the solve. Publish only after the tick succeeds. The existing
compact transition batches and solver rows keep their formats. Shape
and explicit teleport revisions identify geometry invalidation without
treating force, velocity or material edits as new impacts.
[Query and detail contracts](PHYSICS_QUERIES_AND_CONTACTS.md)

## Opt-in translational continuous collision detection

Keep the discrete force, contact and support phases. Enabled dynamic
colliders request relative-motion TOI advancement during pose integration.
Reuse static leaves of the ordinary AABB tree and build swept bounds for
moving targets. Resolve newly hit pairs and touching dynamic neighbors
with the shared velocity solver. Publish transient impacts in a
separate stream and reject the tick when CCD reaches computational or
numeric bounds. This decision originally excluded rotating pairs. The
following decision extends the same machinery to angular motion.
[Architecture comparison](PHYSICS_CCD_RESEARCH.md) · [Public contract](PHYSICS_CCD.md)

## Rotational continuous collision detection

Extend the existing dynamic-body opt-in to angular motion. Retain analytical
casts for fixed orientations and use conservative interval culling for
rotating rectangles. A sampled overlap is required for a new angular impact.
The shared contact solver consumes the actual impact pose and point velocities,
then the remaining segment uses the updated trajectories. The interval search
can report bounded failure, which rejects the tick transactionally. Combining
small-angle AABBs with a disk envelope keeps the existing static-index reuse
and covers complete revolutions. The later sensor decision extends
observation to fixed-orientation sweeps. Public angular casts remain a
proposal. [Design and public contract](PHYSICS_ROTATIONAL_CCD.md)

## Continuous sensor observation

Observe accepted pose-integration segments under an opt-in sensor collider
flag. Use forward and reverse relative convex casts for the two ends of an
overlap interval and publish a separate ordered stream on tick commit.
This preserves the solver's physical time cuts and ordinary contact
publication. Exhausted sensor work rejects the tick without committing
observer or warm-start staging. Rotation requires all intervals, so
rotating rectangle segments expose coverage loss and endpoint state.
[Sensor and snapshot contract](PHYSICS_SENSORS_SNAPSHOTS.md)

## Isolated physics world images

Copy authoritative dense storage, warm-start history and published
observation state. Rebuild collision indices and scratch on first use.
Fork and restore allocate fresh world tokens and return a map for source
handles alive at capture. Fresh tokens prevent names issued after a
capture from aliasing bodies allocated after restoration. A world image
ends at the physics boundary. ECS bindings and the runtime scheduler
retain independent ownership. [Snapshot state inventory](PHYSICS_SENSORS_SNAPSHOTS.md)

## Transactional in-place physics edits

Stage one final draft per affected owner and validate the combined mass,
shape, motion and feature configuration before touching live records.
An optional bounded clearance check compares the final geometry of
all edited and unedited participants. Preserve velocities by default
and compute final inertia once. Direct commit preserves the world
token and existing generations. Whole-world restore would replace
identities and copy unrelated state. [Public contract](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md)

## Public angular sweeps and angular sensor intervals

Share the physical CCD support bounds with a closest-witness sweep query
and a separate sensor interval traversal. The query uses current target
poses and its own budget. Sensors operate on accepted physical segments
and prove both outside and interior intervals. Unclassified sensor
segments carry an explicit coverage record, while a sensor publication
limit still rejects the tick. Keep the linear analytical path and the
physical CCD contact-release rules. [Numerical contract](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md)

## Conservative improvements to physics performance

Share interval-invariant angular calculations across physical CCD, sensor
refinement and public sweeps. A closest sweep may exclude a candidate
only after certifying separation throughout the prefix to the best
confirmed hit. Keep the full search interval for remaining candidates.

Track a bounded set of explicit collider edits against the maintained
spatial index. Transaction clearance reads current leaves and overlays
final draft geometry in deterministic dense blocker order. Use the
original full scan for a structurally stale tree or a transaction close
to the historical scan cap. Cache bulk partition keys in the temporary
order buffer to speed independent index construction after restore.
Snapshots continue to copy authoritative state and observation history.
[Performance measurements and rationale](PHYSICS_PERFORMANCE.md)

## Causal CCD advance budgets

Keep a single authoritative clock and build the impact budget from
dynamic solver dependencies. Give each current contact component one
plus its longest incoming depth. Preserve that depth on participants
so later merges inherit work. Keep the global work ceilings and the
legacy default, with an opt-in causal policy and a separate hard
chronological ceiling. Within a sweep use strict moving-face prefix
proofs to exclude angular candidates that cannot change the winning
impact or its simultaneous group. Recompute trajectories after the
accepted cut. [Design and verification](PHYSICS_CCD_SCALABILITY.md)

## Opt-in parallel physics execution

Use persistent workers for immutable angular geometry and keep its
authoritative reduction in the previous candidate order. Re-evaluate
entries whose speculative window or sample budget differs from the
caller. Solver state, chronology, publication and rollback keep their
existing owner. Use a separate bounded executor for independently owned
world predictions. Caller-owned tickets carry identity, timings, a
completed branch or structured cancellation or failure. Internal
prediction stepping is serial. Neither default stepping nor loading a
snapshot starts workers. [Execution contract and measurements](PHYSICS_PARALLEL_EXECUTION.md)

## Parallel contact velocity islands

Use a shared finite worker set for opt-in angular CCD and velocity
island solving, with one synchronous phase at a time. Construct current
components from the positive-inverse-mass endpoints of prepared
contact groups. Workers preserve the exact constraint order within
each component and own private velocity and impulse state. Apply the
batch only after ordered numerical checking and complete worker
results. Keep position correction, cache maintenance, publication and
CCD chronology on the caller. Connected-island reordering is research
because it changes finite-iteration behavior.
[Solver semantics, results and research](PHYSICS_PARALLEL_SOLVER.md)

## Ordered input and managed native close

Keep native event processing and application updates on the existing
winit thread. Persistent input state and the bounded transient event
batch share a reducer. Delivery follows the application update,
independently of redraw and fixed simulation ticks. Focus and capture
transitions recover held state and report synthetic releases.
Interactive runners expose a borrowed control handle and retain close
requests across updates. Existing runners retain their immediate
close policy. Text activation delegates committed and preedit text to
the platform's input mechanisms. [Input and lifecycle contract](NATIVE_INPUT_LIFECYCLE.md)

### Windows input boundary

Use the approved Windows-specific extension to enrich the winit
window with one thread-affine subclass. Winit retains the primary
event loop, physical keys and IME. The bridge supplies wheel
coordinates, activation, capture transitions, ordinary UTF-16
commits, and explicit owner-scoped clipboard operations. Bind
`windows-sys` 0.52.0 directly using the locked version and keep the
unsafe operations inside the Windows module.

## Retained Studio widgets and external GCSS

STUDIO-001 keeps the immediate region API for existing applications. The editor and component lab use an application-owned retained tree for stable field identity, capture, inherited style and focus restoration. Both reuse the configured overlay and text pipeline. A declarative reconciliation layer would require keys and rules for retaining selection during replacement. The document IDs and explicitly created controls already provide stable identity. An immediate UI can store interaction state by ID. A retained hierarchy supplies parentage for ancestor selectors and modal containment. The first playable editor and retained migration exercise the same authoritative workflow. Release experiments measure construction, full replacement, interaction and idle passes separately. [egui architecture](https://docs.rs/egui/latest/egui/) and [GTK widget hierarchy](https://docs.gtk.org/gtk4/class.Widget.html)

The stylesheet loader computes a complete candidate before publication. The text editor stores UTF-8 byte indices constrained to extended grapheme boundaries. The owner approved the existing locked unicode-segmentation crate as a direct optional text dependency. The STUDIO-001 document used inverse physics transactions and independent snapshot predictions so history preserves live time. [Studio integration](STUDIO.md) and [GCSS](GCSS.md)

## Studio manipulation sessions and measured UI

STUDIO-002 stages viewport geometry using a stable document object ID and its scene revision. A real captured release inside the viewport consumes the session once. The preview uses public overlap queries and the authoritative transaction rechecks clearance. Losing the gesture preserves committed geometry. Inspector name and material drafts remain independent. The editor UI processes ordered input before advancing the fixed-step world.

Measured widget layout opt-in uses the configured painter's text metrics and caches unwrapped intrinsic border-box sizes. Legacy estimates remain available. Text clipping uses the content box, so explicit undersized controls retain predictable overflow. Flex growth and shrink redistribute around constrained children. Incremental cascade evaluation publishes a complete dirty-forest candidate or retains the last computed style and geometry.

Scrollbars, tabs, tooltips and flat popups share the retained tree and existing focus and capture machinery. Popups contain input and restore focus. Tooltips are excluded from pointer hit testing. [Studio interactions](STUDIO.md) and [GCSS](GCSS.md)

## Responsive Studio workspace

Studio opts into maximized startup through the existing native window attributes. The default runner and public WindowConfig fields remain usable by existing callers. Studio delegates restore placement to the operating system. Cross-session placement would need a validated work-area record on current monitors.

Studio derives its root rectangles from the client metrics and uses retained UI for inspector contents, scrolling, focus and capture. The camera stores world-space centre and logical pixels per metre. The viewport centre supplies the pixel anchor. UI scaling changes layout space and the overlay transform, with a matching inverse factor in projection. Rendering and pointer routing share the projection and viewport bounds. Resizing keeps the scene, camera, painter and native window alive. [Studio guide](STUDIO.md)

## STUDIO-003 scene authoring

The owner requested a temporary simulation, stable object identity and persistence. These decisions implement that scope within the sandbox. No engine protocol or dependency changes were needed.

- Keep a typed, ordered Studio document. The same public engine constructors validate authoring and runtime representations. Building from definitions in ID order excludes evolved solver state and gives each world its own handles. A fork of an authoring snapshot could avoid reconstruction but would retain any historical caches and require remapping all handles. The measured 1,000-object Play build took about 0.19 ms at the median here. Stop drops the runtime and its executor.
- Reuse the STUDIO-002 capture and automatic release workflow. Check a group using one engine patch on an isolated fork. For properties outside that patch API, such as body classification, build a complete candidate world before replacing the document. A failed probe or reconstruction leaves authoring handles intact. Probing and rebuilding cost more than in-place mutation. See the 1,000-object group measurement before extending this approach to interactive stress workloads.
- Bounded history stores document values and selected IDs. A successful edit publishes a new representation. Restoration rebuilds handles and cannot rewind a simulation because edits and history are disabled there. Prediction uses a bounded worker-owned fork of an empty world configured from the document, with all objects constructed in order. The returned path represents one explicit dynamic body.
- Keep [versioned Studio files](STUDIO_SCENES.md) separate from ECS scene-json, whose public parser produces an ECS document. The sandbox has no direct serialization crate. The small closed grammar has a count, end marker and bounded input. Numeric conversions and shape validation use Rust and the public engine constructors. Save stages pending properties and file bytes before changing history.
- Preferences contain logical window size and maximization, theme, scale, inspector and snap settings. The OS owns monitor choice and placement. The native runner has no public work-area validation and positioning pair for a safe saved rectangle. No absolute desktop coordinates are restored.

## STUDIO-004 interaction, transactions and owned dialogs

The owner approved independent interaction capabilities, performance work with unchanged validation and scene navigation. Passive panels keep geometric blocking, child routing and scrolling. Widget interaction describes direct hover, focus on press, activation and capture. Reverse clipped bounds preserve paint order without a second spatial hierarchy. For large cold physics edits, cache proposed final bounds within the transaction and charge every ordered check. A conservative fallback retains old behavior. See [measurements and constraints](STUDIO_004.md).

The owner explicitly approved Windows-only unsafe Rust for owned Open, Save As and folder dialogs with additional features of the existing windows-sys 0.52 only. The safe window control owns the call boundary. The Windows module confines the SDK declarations, COM lifetime and returned allocation. A bounded browser worker handles directory reads. The sandbox owns the browser, file associations and preferences. Path entry, confirmation and scene transactions remain available independently of native support. No general unsafe approval follows from this decision.

## FINAL-001 Studio Save As authorization

The owner approved the additive `WindowControl::choose_save_path` method
for selection without an OS overwrite prompt. Existing
`choose_path(FileDialog::SaveAs(..))` callers keep the system confirmation.
Studio uses one replacement decision for typed and selected paths. A
create-only publication conflict opens Studio's confirmation for the
exact destination. Permission and validation errors stay separate from
conflicts. The approval is path-specific and file publication stays
within the existing staged write and rename protocol.

## 013A.1 AI-first runtime direction and composable `AppBuilder`

The owner approved shifting the next engine milestones toward an AI-first
game development workflow:

- **AI-first runtime priorities:** Prioritize a small, composable public
  API, bidirectional declarative scenes built on `scene/json`, and
  automated headless and screenshot verification loops so AI agents can
  author, run, inspect, and verify complete games reliably without manual
  GUI intervention. Keep `sandbox/src/studio/` frozen as a human visual
  editor for now while core runtime ergonomics take priority.
- **Composable `AppBuilder`:** Replace the combinatorial `run*`
  application entrypoints with one `AppBuilder` that composes orthogonal
  options: `WindowConfig`, `WindowStart`, `PresentationConfig`,
  independent `RedrawRate` and redraw callback, startup texture
  registration (`TextureRegistry`) or direct initial state, interactive
  `WindowControl` and managed close handling, configurable fixed update
  cadence defaulting to 60 Hz (`UPDATE_INTERVAL`) with explicit
  validation of zero/out-of-range rates, and opt-in `profiling` hooks.
  Use compile-time mode transitions so invalid combinations (such as
  configuring presentation redraw without `PresentationConfig`, or
  replacing state after binding a redraw callback) are rejected before
  startup. Retain all 12 legacy `run*` functions as thin compatibility
  wrappers forwarding to `AppBuilder` during migration so existing
  sandbox and benchmark callers remain unchanged.

## 013A.2 Physics `u64` user-data tags and unified query facade

- **Optional `u64` user-data tags:** Store an application-owned `user_data: u64`
  (default `0`) directly on dense 2D `Body` and `Collider` records, expose it on
  `BodyState2d` and `ColliderState2d` snapshots and checked getters/setters on
  `PhysicsWorld2d`, and preserve it across snapshots, forks, restores, and
  in-place transactions (`BodyPatch2d` / `ColliderPatch2d`). Keep `BodyDesc2d`'s
  two-field struct layout intact for source compatibility with existing struct
  literals by providing `BodyDesc2d::with_user_data(u64) -> TaggedBodyDesc2d`
  and accepting `impl Into<TaggedBodyDesc2d>` in `create_body` / `spawn_bound`,
  while adding `pub user_data: u64` and `with_user_data(u64)` directly on
  `ColliderDesc2d`. Tag edits never advance physical revisions, clear
  warm-start caches, or invalidate spatial bounds.
- **Unified `PhysicsQueries<'_>` facade:** Add `PhysicsWorld2d::queries()`
  (and `PhysicsRuntime2d::queries()`) returning a zero-allocation borrowed
  facade exposing `point`, `region`, `segment`, `ray`, `shape_overlap`,
  `shape_cast`, and `rotational_sweep` with `impl Into<GeometryFilter2d>`
  filtering, delegating strictly to the existing validated AABB-tree query
  paths without breaking `query`, `query_geometry`, or `query_rotational_sweep`.
  [Production world and lifecycle](PHYSICS_WORLD.md#application-user-data-tags-and-unified-queries-013a2)

## 013B.1 Headless application runner and scripted input

- **Deterministic scripted input (`InputScript` / `ScriptAction`):** Schedule
  key press/release, mouse button press/release, logical cursor movement,
  cursor leave, and focus loss/gain on 0-based tick indices. Actions feed the
  existing `InputState` reducer and `PresentationFrame` pointer tracking
  immediately before each tick, preserving native held/pressed/released,
  cursor, and focus-loss semantics, and clear per-tick transitions after each
  update.
- **CPU-only headless execution (`AppBuilder::build_headless` / `run_headless`):**
  Construct a steppable `HeadlessApp<T, F, M>` or run `N` ticks into a
  `HeadlessRunReport<T>` without creating a winit `EventLoop`, native window,
  or GPU device. Uses `WindowConfig` logical dimensions at scale factor `1.0`
  and delivers exact fixed `Duration` ticks equal to
  `configured_update_interval()`. Supports `LegacyMode` (`&mut Draw2d`) and
  `PresentedMode` (`&mut PresentationFrame`, including CPU presentation
  metrics/picking state), rejects startup GPU `with_textures` cleanly with
  `ApplicationError::InvalidConfig`, and works identically under
  `--no-default-features` and `--all-features`. Offscreen GPU PNG capture is
  deferred to `013B.2`.

## 013B.2 Headless offscreen GPU rendering and PNG capture

- **Shared `RenderCore` and `HeadlessRenderer`:** Extract the surface-independent
  `wgpu` device, geometry/sprite/text pipelines, vertex uploaders, and fixed-size
  offscreen world target into an internal `RenderCore` shared by native `Renderer`
  and the new display-free `HeadlessRenderer`. `HeadlessRenderer::new()` requests
  a surfaceless hardware adapter with software fallback and renders retained
  `Draw2d` (`LegacyMode`) or `PresentationFrame` (`PresentedMode`) scenes into an
  offscreen `Rgba8UnormSrgb` color attachment without creating a native window.
- **Frame readback and opt-in PNG encoding (`CapturedFrame`):**
  `HeadlessApp::capture_frame(&mut renderer)` (along with
  `HeadlessRenderer::render_draw2d` and `render_presentation`) reads back tightly
  packed top-down RGBA8 sRGB pixels (`CapturedFrame { width, height, rgba }`),
  stripping `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` row padding. PNG encoding
  (`CapturedFrame::to_png_bytes` and `CapturedFrame::save_png`) is gated behind
  the existing optional `asset-png` Cargo feature so `--no-default-features`
  builds remain zero-warning and CPU-only `build_headless` / `run_headless`
  execution incurs no GPU startup cost.

## 013C Bidirectional `scene/json`, physics `user_data` schema, and AI authoring guide

- **Deterministic pretty & compact JSON encoding:** Retain deterministic,
  sorted-key pretty output in `scene::json::encode_json` and add
  `scene::json::encode_json_compact` sharing the same depth/byte validation
  and key-sorted wire serializer.
- **Bidirectional `SceneCodecs` and live physics capture:** Add
  `SceneCodecs::register_bidirectional`, `EntityEncoder`, `EncodeError`,
  `SceneEncodeError`, `encode_instance`, and `encode_world` without changing
  existing decode-only `register` callers. Add `AuthoredBody2d::from_world`,
  `decode_json_body`, `encode_json_body`, `encode_physics_scene`, and
  `encode_physics_json_scene` so live ECS and physics scenes round-trip cleanly
  into deterministic JSON documents.
- **Authored physics `user_data`:** Add optional `user_data: u64` (defaulting
  to `0` when omitted) to `AuthoredBody2d` and the version 1 JSON physics
  schema on both body and collider objects, preserving tags through
  `instantiate_physics` into `PhysicsWorld2d` and back on encode.
- **AI authoring guide:** Publish [AI Game Authoring Guide](AI_GAME_GUIDE.md)
  covering `AppBuilder`, `PhysicsWorld2d` + `queries()`, headless visual
  verification (`HeadlessApp` + `HeadlessRenderer`), bidirectional `scene/json`,
  and feature/coordinate conventions for `013D` dogfooding.

## 013E Post-dogfooding API, dependency, and headless text polish

Following `013D` standalone game dogfooding, four targeted runtime and
packaging fixes were implemented:

- **Non-yanked `serde` requirement:** Relax `crates/engine/Cargo.toml`'s
  `serde` pin from yanked `=1.0.229` to `1.0` and lock `Cargo.lock` to
  `serde` / `serde_core` / `serde_derive` `1.0.230` so fresh standalone
  downstream projects resolve cleanly.
- **Top-level re-exports:** Re-export `CcdConfig2d` and `ContactTransition`
  at `gamorama5000_engine::physics::*` (alongside existing
  `SensorTransition2d`) and `JsonMap` (`serde_json::Map`) at
  `gamorama5000_engine::scene::json::*` so downstream crates need no direct
  `serde_json` dependency for bidirectional codecs.
- **Single-shot headless glyph flush:** Add an explicit `RedrawBudget`
  (`Bounded` vs `Unbounded`) on the text `Atlas` / `NativeText`. Native
  interactive windows keep the real-time per-redraw budget (`64` attempts /
  `256 KiB`), while `HeadlessRenderer::render_presentation` uses
  `begin_redraw_unbounded` so single-shot captures render >64 unique glyphs
  completely without warm-up frames.
- **Guide accuracy:** Update [AI Game Authoring Guide](AI_GAME_GUIDE.md) with
  `JsonMap`, `Fonts` / `TextStyle` / `draw_layout`, the CCD & continuous
  sensor event split (`contact_batches`, `ccd_impact_batches`,
  `sensor_observation_batches`), and `PresentationFrame::pointer()` /
  `Pick2d` screen-to-world aiming.

## 013F Cold-start benchmark ergonomics and native/headless parity

Following the Scrapyard Skirmish cold-start benchmark, seven API, runtime
parity, and documentation friction items were addressed without adding
dependencies or changing `ApplicationError`:

- **Idempotent `texture_registry()`:** `RenderCore::texture_registry` now
  reuses an existing `SpriteRenderer` / `TextureStore` on repeat calls
  instead of replacing it, preserving all previously issued `TextureHandle`s
  across `HeadlessRenderer::texture_registry()` calls.
- **`Color` accessors & `.with_alpha()`:** Expose `pub const fn` accessors
  `components`, `r`, `g`, `b`, `a` and `Color::with_alpha(f32)` using the
  same clamping and NaN handling as `Color::rgba`.
- **Shared native & headless texture startup:** Add
  `AppBuilder::try_with_textures` (accepting any `Display` error and
  reporting startup failures via `ApplicationError::GraphicsInitialization`)
  and `AppBuilder::build_headless_with_renderer` (running startup texture
  initializers on a `HeadlessRenderer` and binding its texture owner),
  keeping `with_textures` and CPU-only `build_headless` backward-compatible.
- **Physics, camera, & scripted-input conveniences:** Forward
  `body_user_data`, `set_body_user_data`, `collider_user_data`, and
  `set_collider_user_data` on `PhysicsRuntime2d`; expose `position`,
  `rotation`, and `zoom` getters on `Camera2d`; add
  `InputScript::mouse_click(tick, x, y, button)`.
- **Guide coverage:** Expand [AI Game Authoring Guide](AI_GAME_GUIDE.md)
  with tick-0 picking fallback, `PhysicsRuntime2d` scene runtime usage,
  shared native/headless sprites, `TextLayout::anchor_in`, and UI choice
  guidance.

## 014A Spritesheets, UV sub-regions, and deterministic `Flipbook` animation

- **Normalized `SpriteRegion` with UV mirroring:** Add a `Copy`, validated
  `SpriteRegion` (`SpriteRegion::FULL`, `from_uv`, `from_pixels`, `flipped`,
  `with_flip_x`, `with_flip_y`). Horizontal and vertical flips swap UV edges
  without reversing vertex winding order, preserving full sprite batching and
  requiring no extra shader variants or duplicate textures.
- **Unified `SpriteSource` & rotated sub-region draws:** Generalize
  `Draw2d::draw_sprite_region` and `DrawLayer2d::draw_sprite_region` to accept
  `impl Into<SpriteSource>` so both existing `[u32; 4]` pixel rectangles and
  normalized `SpriteRegion` values work seamlessly without breaking callers.
  Add `draw_sprite_rotated` and `draw_sprite_region_rotated` rotating around
  the destination rectangle's center while composing with any active
  `set_transform`.
- **`SpriteSheet` & `Flipbook`:** Add `SpriteSheet` (`grid` and
  `grid_with_padding`, `region(col, row)`, row-major `frame(index)`,
  `frame_count`, `texture`) and deterministic `Flipbook` (`new`, `from_range`,
  `advance`, `current_frame`, `current_region`, `is_finished`, `reset`) using
  bounded per-frame accumulation with exact modulo wrapping (`looping = true`)
  or final-frame clamping (`looping = false`). Re-export all four types at
  crate root (`gamorama5000_engine::{SpriteRegion, SpriteSource, SpriteSheet, Flipbook}`).

## 014B AI Sprite Authoring Kit (`SpriteImage`, `PixelSprite`, `SpriteCanvas`)

- **Owned CPU `SpriteImage` & cleanup pipeline:** Add `SpriteImage` (bounded
  `<= 4096 x 4096` top-down RGBA8 buffer) with `new_transparent`, `from_rgba`,
  `from_decoded_png` (`asset-png`), `get_pixel`/`set_pixel`, `flip_horizontal`,
  `mirror_left_to_right`, padded 4-neighbor `with_outline` (and
  `with_outline_in_place`), `scale_nearest`, 4-corner BFS
  `flood_fill_transparent_from_corners(tolerance)`, `trim_transparent`,
  `pack_strip`, and one-line GPU upload (`SpriteImage::upload` /
  `TextureRegistry::register_sprite_image`).
- **ASCII pixel-art builder (`PixelSprite`):** Add `PixelSprite::parse` and
  `PixelSprite::parse_mirrored_x` with default transparent `.` / `' '` markers
  and contextual `SpriteParseError` reporting (`Empty`, `RaggedRow`,
  `UnknownChar`, `TooLarge`).
- **CPU shape baker (`SpriteCanvas`):** Add deterministic straight-alpha
  `source-over` rasterization for `clear`, `fill_rect`, `fill_rounded_rect`,
  `fill_circle`, `stroke_circle`, `stroke_line`, and 2×2 supersampled
  `fill_polygon` using pure Rust with zero `unsafe` and zero external crates.
  Re-export `SpriteImage`, `PixelSprite`, `SpriteParseError`, and
  `SpriteCanvas` at crate root.

## 014C Procedural retro SFX synth, silent audio parity, and `ParticleSystem2d`

- **Pure-Rust procedural SFX synth (`sfx.rs`):** Provide `Waveform` (`Sine`,
  `Square`, `Triangle`, `Sawtooth`, seeded `Noise`) and `SfxSpec` (with
  `laser`, `jump`, `hit`, `explosion`, `pickup`, and `ui_click` presets,
  exponential/linear pitch sweeps, attack/decay envelopes, `synthesize_f32`,
  `synthesize_pcm`, and 44-byte RIFF/WAVE `encode_wav`) unconditionally so
  sound synthesis works and tests cleanly under `--no-default-features`.
- **Headless-safe `AudioSystem` parity (`audio.rs`):** Add
  `AudioSystem::new_silent()`, `AudioSystem::new_or_silent()`,
  `AudioStatus::Silent`, `AudioSystem::load_sfx(&SfxSpec)`, and in-memory
  16-bit PCM `AudioSystem::load_wav_bytes` (working under `--features audio`
  without `audio-files` or audio hardware). Preserve `AudioSystem::disabled()`'s
  existing `AudioError::Unavailable` playback contract while letting games
  share one struct across native and headless runs.
- **Deterministic 2D particle bursts (`particles.rs`):** Add bounded
  `ParticleSystem2d` (`new(max_particles, seed)`, `emit_burst`, `update`,
  `draw(&mut DrawLayer2d)`, `draw_legacy(&mut Draw2d)`, `active_count`,
  `clear`) and `ParticleBurstConfig` (`sparks`, `explosion`, `puff`) using a
  seeded deterministic PRNG and swap-remove expiration. Re-export `Waveform`,
  `SfxSpec`, `ParticleShape`, `ParticleBurstConfig`, and `ParticleSystem2d`
  at crate root.

## 014E Benchmark v2 packaging, continuous sensor JSON, query tags, sRGB colors, and 60 Hz timing

Following the Milestone 014 Benchmark v2 (`Scrapyard Skirmish v2`) cold-start
run, five concrete packaging, schema, and ergonomic items were resolved:

- **Direct vendored `kira` path dependency:** Point `crates/engine/Cargo.toml`
  directly to `path = "../../third_party/kira-0.12.6"`, remove the workspace
  `[patch.crates-io]` override, and exclude `third_party/kira-0.12.6` from
  workspace members in root `Cargo.toml` so standalone downstream projects
  enabling `features = ["audio"]` compile cleanly without workspace patches.
- **Authored `"continuous_sensor"` in `scene/json`:** Add optional
  `"continuous_sensor": bool` (default `false`, requiring `"sensor": true`)
  on `gamorama5000.physics_body2d` colliders and `AuthoredBody2d`, enabling
  `set_sensor_continuous(collider, true)` during `instantiate_physics` and
  preserving it through `AuthoredBody2d::from_world` and
  `encode_physics_json_scene` (omitted when `false`).
- **Borrow-free query hit `user_data`:** Populate `body_user_data: u64` and
  `collider_user_data: u64` directly on `#[non_exhaustive]` `GeometryHit2d`
  and expose `GeometryQueryResult2d::{body_user_data, collider_user_data}`
  so callers can inspect tags while holding a `queries()` result without
  re-borrowing the world.
- **sRGB color constructors:** Add `Color::srgb(r, g, b, a)` and
  `Color::srgb_u8(r, g, b, a)` using IEC 61966-2-1 sRGB-to-linear conversion
  with linear clamped alpha.
- **Rounded-up `update_interval_from_hz` (`div_ceil`):** Align
  `UPDATE_INTERVAL` and `update_interval_from_hz` with `RedrawRate::interval`
  using `1_000_000_000_u64.div_ceil(hz)` (`16_666_667 ns` at 60 Hz) so a
  60 Hz `AppBuilder` tick always steps a 60 Hz `FixedStepScheduler` on tick 0.

## 015A Opt-in built-in fallback font (`builtin-font`) and `OverlayUi` game HUD/menu kit

- **Opt-in `builtin-font` feature (`crates/engine/Cargo.toml`, `text.rs`):**
  Add an optional, non-default `builtin-font = ["text"]` Cargo feature that
  embeds the repository's SIL Open Font License 1.1 Noto Sans Regular font
  (`crates/engine/assets/fonts/noto-sans-regular.ttf`, alongside
  `noto-sans-ofl.txt`) via `include_bytes!`. Expose `Fonts::with_builtin()`
  and `Fonts::load_builtin(&mut self)` backed by a process-wide
  `OnceLock<Arc<[u8]>>` so repeated calls deduplicate cleanly and
  `--no-default-features` / `text`-only builds carry zero embedded font bytes.
- **Immediate-style `OverlayUi` helper (`overlay_ui.rs`):** Provide a small,
  deterministic per-tick overlay builder (`OverlayUi::new` always available;
  `OverlayUi::with_fonts` gated on `text`) bound to `&mut PresentationFrame`
  and `&InputState` using `[f32; 4]` top-left logical rectangles matching
  `DrawLayer2d` and `TextLayout::anchor_in`. Expose `OverlayTheme::dark()`
  (sRGB defaults), `OverlayButtonStyle::accent(...)`, `centered_rect`,
  `scrim` / `scrim_with_blocking`, `panel`, `progress_bar`, `interactive_box`,
  and (`text`) `label` / `label_aligned` / `button` / `button_styled`.
  Track `consumed_pointer() -> bool` across hovered/clicked widgets and modal
  scrims so gameplay code can gate world clicks in one check
  (`if !ui.consumed_pointer()`), while keeping `ui::ButtonResponse`,
  `WidgetTree`, and GCSS intact for complex forms and editor UIs.

## 015B Retained UI dark-mode GCSS preset, fluent `UiBuilder`, and `PresentationFrame` driver

- **Built-in GCSS dark-mode preset (`ui/presets.rs`):** Add validated
  `DARK_THEME_GCSS` and `dark_theme_stylesheet()` harmonized with
  `OverlayTheme::dark()` (using custom properties and `13px..=22px` font sizes,
  covering `.scrim`, `.card`, `.panel`, `.column`, `.row`, `.title`, `.label`,
  `.subtitle`, `.btn`, `.btn-primary`, `.btn-danger`, `.field`, `.toggle` /
  `checkbox`, `.scroll-list`, and `.list-item` with `:hover`, `:active`,
  `:focus`, `:checked`, `:selected`, and `:disabled` rules). Set
  `pointer-events: none` on `:root` so floating retained cards pass outside
  world clicks through cleanly while `.scrim` or `set_modal` blocks them.
- **Fluent `UiBuilder`, `UiScreen`, and `WidgetTree::drive_presentation` (`ui/screen.rs`):**
  Provide `UiBuilder` for constructing retained hierarchies (`scrim`, `card`,
  `card_sized`, `panel`, `row`, `column`, `scroll_list`, `title`, `label`,
  `muted_label`, `button`, `primary_button`, `danger_button`, `list_item`,
  `checkbox`, `text_field`) while returning every underlying `WidgetId`.
  Provide `UiScreen` (owning `WidgetTree`, `WidgetPainter`, and per-field
  `TextBuffer`s, with `with_dark_theme` and `#[cfg(feature = "builtin-font")]
  with_builtin_dark`) plus `WidgetTree::drive_presentation` to run pre-routing
  measured layout, ordered event/text-buffer routing, checkbox toggling,
  post-routing layout refresh, overlay painting, and `UiFrameReport`
  (`activated`, `actions`, `consumed_pointer`, `consumed_keyboard`, `focused`,
  `hovered`) in one call across both native and headless runners.

## 016A Offline single-file HTML `scene/json` visual inspector & level editor

- **Zero-dependency browser editor (`tools/scene-inspector.html`):** Ship a
  single-file, 100% offline HTML5 `<canvas>` inspector and level editor with
  no npm/Node build pipeline or external CDN scripts. Match the strict
  `scene/json` v1 envelope (`format_version`, `last_entity_id`, `entities`) and
  `gamorama5000.physics_body2d` v1 schema field-for-field (`static` /
  `kinematic` / `dynamic`, Y-up meters + CCW radians, `circle` / `box`
  colliders, `friction` / `restitution`, `category` / `mask`, `user_data` tags,
  and `sensor` / `continuous_sensor` invariants) while preserving arbitrary
  custom game components untouched across load/edit/export round-trips.
- **Verified sample scene (`tools/sample_arena.json`):** Maintain a canonical
  10-entity sample arena exercising static walls/ramps/bumpers, kinematic
  sweepers, dynamic boxes/circles, discrete and continuous sensors, `user_data`
  tags, and custom components (`game.label`, `game.visual`, `game.goal`),
  embedded in `tools/scene-inspector.html` and verified by a `scene-json`
  Rust unit test through `parse_json` -> `instantiate_physics` ->
  `encode_physics_json_scene`.

## 016B Deterministic headless replay recorder (`ReplayRecorder`) and offline replay scrubber

- **Headless replay recording (`replay.rs`):** Add deterministic, allocation-light
  `ReplayRecorder`, `ReplayTrace`, `ReplayFrame`, `ReplayBody`, `ReplayRay`,
  `ReplayEvent`, and `ReplayMetric` unconditionally (working under
  `--no-default-features` and `--all-features`). Encode world-token-independent
  deterministic body IDs from `(generation, slot)` so identical `PhysicsWorld2d`
  runs produce bit-exact traces, deduplicate physics event batches across ticks,
  and gate JSON serialization (`to_json_pretty`, `from_json_str`,
  `write_json_file`) behind the existing `scene-json` feature without adding
  dependencies or enabling `serde/derive`.
- **Offline HTML replay scrubber (`tools/replay-scrubber.html` &
  `tools/sample_replay.json`):** Ship a zero-dependency, 100% offline timeline
  scrubber matching `tools/scene-inspector.html`'s dark-mode Y-up canvas with
  Play/Pause/Step/Speed/Loop controls, event markers on the timeline, velocity
  vectors, motion trails, raycasts, event flashes, live selected-body readouts,
  frame metrics, and a filterable jump-to-tick event log. Embed the engine-generated
  60-tick `tools/sample_replay.json` fixture and verify it via a `scene-json`
  Rust unit test.

## Future proposals

Procedural audio extensions and explicit backend replacement remain
proposals. The current audio asset interface already accepts
application-generated PCM. [Audio design proposal](AUDIO_ARCHITECTURE.md)

Future library selections, simulation timing policies, engine subsystem
designs, and editor integration remain open. [Provisional roadmap](ROADMAP.md)
