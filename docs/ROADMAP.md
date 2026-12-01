# Roadmap

This roadmap is provisional. Milestone 1 established the workspace, engine
library, sandbox, and project documentation. Milestone 2 added the first native
window and application lifecycle. Milestone 3 added paced updates and delta
time. Milestone 4 added keyboard and mouse input to the update callback.
Milestone 5 added a GPU surface, graphics pipeline, and first colored triangle.
Milestone 6 established the 2D drawing API and interactive sandbox scene.
Assignment 006B extends it with filled circles, outlines, and lines.
Assignment 006C adds repeatable CPU and native rendering measurements for
that foundation. Assignment 006C.1 uses those measurements to validate
packed vertex serialization and reuse of circle directions.
Assignment 006D adds world coordinates, uniform object transformations, a
movable 2D camera, and screen overlays within the same batch.
Assignment 006E adds immutable RGBA8 textures, sprite-sheet regions, and
ordered textured and untextured batches.
Milestone 7 starts with an isolated ECS comparison experiment. Assignments
007A.0 through 007A.3 cover the shared framework, independent sparse-set
and archetype prototypes, then controlled evaluation. Assignment 007B
will implement the selected production architecture.
[Experimental protocol](../experiments/ecs/PROTOCOL.md)

Assignment 007A.0 established the common framework and reference oracle.
Assignment 007A.1 adds the independent sparse-set candidate and its
preliminary verification. Assignment 007A.2 adds the independent archetype
candidate and matching smoke coverage. Assignment 007A.3A adds protocol 2,
expanded workloads and a controlled Windows runner. Assignment 007A.3B
completed the controlled comparison. The owner approved archetype storage as
the starting direction. Assignment 007B.0 defined the approved architecture
and validated its core storage and borrowing mechanisms with standalone Rust.
Assignment 007B.1 implements identity and registration. Assignment 007B.2
connects dynamic typed columns and archetype migration to the public entity
lifecycle. Assignment 007B.3 adds shared and exclusive typed queries with
up-front validation and typed column binding.
[Sparse-set experiment](../experiments/ecs/SPARSE_SET.md) ·
[Archetype experiment](../experiments/ecs/ARCHETYPE.md) ·
[Protocol 2](../experiments/ecs/PROTOCOL_V2.md) ·
[Evaluation plan](../experiments/ecs/EVALUATION_PLAN.md) ·
[Controlled evaluation results](../experiments/ecs/EVALUATION_RESULTS.md)

Assignment 007B.4 adds application-owned deferred structural commands
and ordered flush outcomes. Assignment 007B.5 integrates the ECS in
the particle sandbox and records production diagnostics, CPU baselines
and native rendering verification. The owner accepted Milestone 7's
native behavior, including the 50,000-entity preset. Assignment 007B.6
documents the integration code-generation anomaly and the evidence for
retaining the existing ECS architecture.
[007B.5 baseline and native checks](ECS_BASELINE.md) ·
[007B.6 code-generation investigation](ECS_CODEGEN.md)
[007B.1–007B.5 acceptance criteria](ECS_ARCHITECTURE.md#proposed-implementation-assignments)

Assignment 008A.0 established the scene architecture and tested codec
feasibility. The owner approved the direction for 008B.1, which implements
the format-independent document model, persistent IDs and structural editing.
Assignment 008B.2 adds typed codec registration, schema validation and
the reconstruction boundary. Assignment 008B.3 implements format-independent
staged instantiation and authored binding lookup. Assignment 008B.4
implements optional strict JSON and authored file I/O, including
deterministic output and checked Windows file replacement. Assignment
008B.5 implements the selectable authored arena, staged reload,
reset and authored saving with reusable application textures. Milestone
8 implementation and agent verification are complete, pending external
review and the owner's Windows smoke acceptance.
[Scene architecture](SCENE_ARCHITECTURE.md)

Assignment 009A.0 proposes 2D physics architecture and records isolated
feasibility results for fixed stepping, ECS access and circle impacts.
The owner approved the initial isolated research direction. Assignment
009A.1 verifies conservative AABBs and contact manifolds for circles and
oriented boxes. 009A.2A carries that checked geometry into an isolated
broad-phase contract, exact brute-force oracle and bounded reference
pilots. 009A.2B implements and pilots the uniform grid and sweep.
009A.2C implements and pilots the dynamic AABB tree with exact
and sampled verification. 009A.2D.0 verifies an opt-in spatial
median build. The frozen 009A.2D comparison is complete and recommends
a dynamic AABB tree with bulk construction for staged scene loads,
adopted in 009B.2A. The isolated 009A.3
solver investigation is complete and proposes a warm-started,
two-point scalar solver as a production verification starting point.
Tall-stack and high-ratio stability limits remain open, alongside
final tolerances and solver integration.
009B.1 adds the production headless physics world with generational
body and collider identities, dense storage and checked lifecycle
operations. 009B.2A adds production geometry, a dynamic AABB tree and
bounded canonical contacts. 009B.2B adds fixed stepping, gravity and
forces, scalar response, contact caching and bounded correction with
logical rollback on failure. Headless correctness and the initial
complete-step baseline are complete. Application scheduling and
ECS synchronization are implemented in 009B.3A, together with the
first native rigid-body sandbox. 009B.3B.1 implements authored physics
scene staging, controlled live edits and a native file reload/save
demonstration. 009B.3B.2 adds discrete collision and sensor transitions,
current-pose spatial queries and a separate interaction view. 009C adds
the interactive laboratory, validated tools, deterministic stress
presets and a short native CPU baseline. The initial 2D physics scope is
implemented and validated, ready for external closure review.
[Proposed physics architecture](PHYSICS_ARCHITECTURE.md) ·
[Collision geometry research](PHYSICS_GEOMETRY.md) ·
[Broad-phase research protocol](PHYSICS_BROADPHASE_PROTOCOL.md) ·
[Grid, sweep and tree candidates](PHYSICS_BROADPHASE_CANDIDATES.md) ·
[Tree spatial-quality investigation](PHYSICS_TREE_SPATIAL_QUALITY.md) ·
[Final broad-phase evaluation](PHYSICS_BROADPHASE_EVALUATION.md) ·
[Contact solver investigation](PHYSICS_SOLVER.md) ·
[Production physics world](PHYSICS_WORLD.md) ·
[Production collision detection](PHYSICS_COLLISION.md) ·
[Production simulation](PHYSICS_SIMULATION.md) ·
[Runtime integration](PHYSICS_INTEGRATION.md) ·
[Authored physics scenes](PHYSICS_SCENES.md) ·
[Events and spatial queries](PHYSICS_INTERACTION.md) ·
[Interactive laboratory](PHYSICS_LAB.md)

## Planned milestone 10 assignments

010A.0 records the asset and audio architecture.
010B.1 implements the asset-root and bounded file APIs, optional PNG
preload and dependency licensing inventory, with a native atlas
demonstration. [Asset management](ASSET_MANAGEMENT.md) ?
[Dependency licensing](DEPENDENCY_LICENSING.md)
The subsequent audio assignments remain proposals. Audio playback proves one voice lifecycle before
adding game routing and demonstrations. Each dependency gate requires
owner approval and a scoped resolution audit.

| Assignment | Objective and required functionality | Prerequisites | Correctness and verification | Deferred |
| --- | --- | --- | --- | --- |
| 010B.1 (implemented) | Asset root and validated logical paths. Load static PNG textures, cache them by file and filtering policy, and preserve generated RGBA8 through the existing upload API. | Approve asset contract and optional PNG dependency. | Headless path, bounds, malformed-input and cache/publication tests. Windows upload, sharing, sprite/atlas visuals and startup cleanup. | Dynamic GPU unloading, arbitrary image formats, async loading and hot reload. |
| 010B.2 | Audio foundation with checked PCM and bounded WAV/Vorbis decoding. Add shared static assets, play/stop/pause/gain, looping, voice capacity and disabled audio. | 010B.1 root policy and separately approved Kira/CPAL and Symphonia graph, including MPL review. | Mock checks for mixing and lifetime, corrupt input, saturation and cleanup. Native startup, effects, generated PCM, overlap and close. Measure decode/admission without claiming audible success. | General streaming, automatic recovery, custom real-time sources, generalized mixing graph. |
| 010B.3 | Integrate a bounded decoded music loop, master/music/SFX controls and 2D panning. Connect selected gameplay events through application glue. | 010B.2 verified voice and decoded-memory contracts. | Headless group and positional mapping, event deduplication across ticks, failure and lifetime tests. Windows channel and loop listening, contact/use-trigger smoke and a bounded load observation. | Streaming unless the soundtrack demonstrably exceeds the budget, general 3D audio, impact synthesis and automatic ECS emitters. |
| 010C | Add a selectable laboratory using the production asset and audio APIs. Exercise file/PCM reuse, overlap, group controls, panning, capacity, disabled output and shutdown. | 010B.3 production integration. | Preserve earlier modes. Verify lab controls, Windows output and owner listening. Collect a few CPU/buffer-budget observations and document caveats. | Visual sound editor, extensive tuning, custom mixer and large benchmark campaign. |

[Asset architecture proposal](ASSET_ARCHITECTURE.md) ?
[Audio architecture proposal](AUDIO_ARCHITECTURE.md)

## Planned rendering follow-up before UltraMegaPang

Define independently configurable developer viewport policy, internal
render resolution and UI scaling. Treat aspect-ratio/letterbox policy,
screen-to-world coordinate conversion and DPI behavior as explicit
parts of the mapping. Render interpolation needs a separate timing
decision. Milestone 10 does not implement this rendering work. The
visual editor and 3D engine remain later milestones.

[Windows smoke check](../README.md#manual-windows-smoke-check)

1. Project foundation
2. Window management and application lifecycle
3. Game loop and timing
4. Input management
5. GPU initialization and first rendered triangle
6. 2D rendering
7. Entity component system
8. Scene management and serialization
9. 2D physics
10. Audio and asset management
11. First playable game
12. Visual editor
13. 3D rendering and physics
