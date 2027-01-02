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
010B.2 implements native audio and the bounded asset and voice lifecycle.
010B.3 adds fixed mixing groups, spatial playback and a small physics
integration example. Subsequent audio assignments remain proposals. Each dependency gate
requires owner approval and a scoped resolution audit. [Production audio](AUDIO.md)

| Assignment | Objective and required functionality | Prerequisites | Correctness and verification | Deferred |
| --- | --- | --- | --- | --- |
| 010B.1 (implemented) | Asset root and validated logical paths. Load static PNG textures, cache them by file and filtering policy, and preserve generated RGBA8 through the existing upload API. | Approve asset contract and optional PNG dependency. | Headless path, bounds, malformed-input and cache/publication tests. Windows upload, sharing, sprite/atlas visuals and startup cleanup. | Dynamic GPU unloading, arbitrary image formats, async loading and hot reload. |
| 010B.2 (implemented) | Checked PCM, bounded WAV/Vorbis decoding, shared static assets, independent voices and disabled audio. | 010B.1 root policy and the approved Kira lifecycle patch, CPAL and Symphonia graph. | Captured stereo samples, corrupt-input and reclamation tests, Windows native smoke, bounded timing observations. Owner listening is pending. | General streaming, device recovery, custom real-time sources, generalized mixing graph. |
| 010B.3 (implemented) | Static music, master/music/effects controls, 2D attenuation and stereo pan, and physics-event audio in the sandbox. | 010B.2 verified voice and decoded-memory contracts. | Headless stereo and lifetime tests, event deduplication and rollback tests, Windows controls and scene smoke, bounded release measurements. Owner listening is pending. | Streaming, 3D audio, real-time synthesis, automatic ECS emitters and confirmed runtime backend health. |
| 010C (laboratory implemented) | Selectable spatial, stereo, resource and physics modes using production APIs. | 010B.3 production integration. | Windows strict and disabled smoke, device-free stereo and ownership tests, prior-mode regressions. Owner listening for the new models is pending. | Visual audio editing and large research campaigns. |
| 010C.1 (implemented) | Native worker snapshots, fresh admission checks and confirmed terminal teardown that preserves the live catalog. | Approved Kira lifecycle and incremental health patches. | Controlled ownership, Windows playback and gated failure, laboratory smoke and combined patch audit. | Physical endpoint disconnection verification, idle rediscovery and backend replacement. |

Milestone 010 meets its observable-health and ownership requirements and
is recommended for closure after external review. Owner listening for
alternative panning and physical endpoint testing remain separate checks.
[Audio laboratory](AUDIO_LAB.md) · [Backend health](AUDIO_BACKEND_HEALTH.md)

[Asset architecture proposal](ASSET_ARCHITECTURE.md) ?
[Audio architecture proposal](AUDIO_ARCHITECTURE.md)

## Planned rendering follow-up before UltraMegaPang

011B implements pure viewport mapping. 011C implements direct native
presentation, an independent overlay and event-time world picking.
011D.2A.1 validated the font and raster dependency in isolation.
011D.2A.2 adds opt-in CPU font admission, Latin shaping and immutable
logical layouts. 011D.2B is the proposed next stage for coverage masks
and ordered native text drawing. UI, internal render resolution and
interpolation require separate decisions.
[CPU text core](TEXT_CORE.md) ·
[Text implementation plan](TEXT_RENDERING_IMPLEMENTATION_PLAN.md) ·
[Native presentation](NATIVE_VIEWPORT_PRESENTATION.md) ·
[Staged viewport plan](VIEWPORT_RENDERING_IMPLEMENTATION_PLAN.md)

## Phase 2 / Milestone 013 — AI-first game development runtime (Completed)

Following Phase 1 stabilization, Milestone 013 prioritized runtime
ergonomics, deterministic declarative scenes, and automated verification
so AI agents can author and test games end to end. `sandbox/src/studio/`
remains frozen as a human editor during this phase.

| Stage | Scope | Status |
| --- | --- | --- |
| 013A — API simplification | Unify the 12 `run*` entrypoints behind a composable `AppBuilder` with configurable update cadence (`013A.1`), followed by physics `u64` user-data tags and unified `PhysicsQueries` facade (`013A.2`). | Completed |
| 013B — Headless & visual AI feedback loop | Deterministic CPU-only `HeadlessApp` + `InputScript` (`013B.1`) and opt-in `HeadlessRenderer` offscreen GPU RGBA8/PNG capture (`013B.2`) so agents can visually verify rendered games without a live desktop session. | Completed |
| 013C — Bidirectional `scene/json` & AI authoring guide | Round-trip `scene/json` encoding (pretty + compact), bidirectional `SceneCodecs`, authored physics `user_data`, live physics scene capture, and concise [AI Game Authoring Guide](AI_GAME_GUIDE.md). | Completed |
| 013D — AI dogfooding | Build and verify a complete 2D game through the public API, declarative scenes, and headless visual loop to uncover and close remaining ergonomic gaps. | Completed |
| 013E — Post-dogfooding polish | Relax yanked `serde` pin (`1.0.230`), add `physics::{CcdConfig2d, ContactTransition}` and `scene::json::JsonMap` re-exports, flush >64 glyphs in single-shot `HeadlessRenderer` captures, and expand [AI Game Authoring Guide](AI_GAME_GUIDE.md). | Completed |
| 013F — Cold-start benchmark polish | Idempotent `texture_registry()`, `Color` accessors & `.with_alpha()`, `AppBuilder::try_with_textures` + `build_headless_with_renderer`, `PhysicsRuntime2d` `user_data` forwarding, `Camera2d` getters, `InputScript::mouse_click`, and expanded [AI Game Authoring Guide](AI_GAME_GUIDE.md). | Completed |

## Milestone 014 — 2D Polish & AI Asset Ergonomics (Completed)

Milestone 014 built directly on the validated 013 runtime and cold-start
benchmark to give AI-authored 2D games crisp animation, procedural sprite
authoring, retro audio/juice, and a second cold-start benchmark pass.

| Stage | Scope | Status |
| --- | --- | --- |
| 014A — Spritesheets, UV sub-regions, & `Flipbook` | Normalized `SpriteRegion` (with `flip_x`/`flip_y`), `draw_sprite_region` / `draw_sprite_region_rotated`, `SpriteSheet` grid slicing, and deterministic `Flipbook` animation. | Completed |
| 014B — AI Sprite Authoring Kit | `SpriteImage` cleanup/strip-packing, `PixelSprite` ASCII/palette grids with `parse_mirrored_x` + `with_outline`, and `SpriteCanvas` CPU shape-to-texture baker. | Completed |
| 014C — Audio & Juice Ergonomics | Pure-Rust procedural retro SFX synth (`SfxSpec` + `Waveform`), headless-safe `AudioSystem::new_silent()` / `new_or_silent()` + `load_sfx` / `load_wav_bytes`, and deterministic `ParticleSystem2d` bursts. | Completed |
| 014D — Benchmark v2 | Standalone cold-start game (`Scrapyard Skirmish v2`) exercising spritesheets, flipbook animation, procedural sprites/audio, and particles. | Completed |
| 014E — Benchmark v2 polish | Direct vendored `kira` path dependency, `"continuous_sensor"` in `scene/json`, `GeometryHit2d` / `GeometryQueryResult2d` `user_data`, `Color::srgb` / `srgb_u8`, `div_ceil` 60 Hz update interval, and expanded [AI Game Authoring Guide](AI_GAME_GUIDE.md). | Completed |

## Planned Milestones 015–018

### Milestone 015 — AI-Ergonomic UI & Built-in Typography (Completed)

| Stage | Scope | Status |
| --- | --- | --- |
| 015A — `builtin-font` & `OverlayUi` | Opt-in `builtin-font` Cargo feature (`Fonts::with_builtin` / `Fonts::load_builtin` embedding SIL OFL Noto Sans Regular) and immediate-style `OverlayUi` game HUD/menu kit (`scrim`, `panel`, `label`, `progress_bar`, `button`, `button_styled`, `centered_rect`, automatic `consumed_pointer()` world-click gating). | Completed |
| 015B — Retained `WidgetTree` + GCSS ergonomics | Built-in `DARK_THEME_GCSS` / `dark_theme_stylesheet()` preset, fluent `UiBuilder` & `UiScreen` (auto-managed `TextBuffer` fields and checkbox toggles), and one-line `PresentationFrame` driver (`UiScreen::update_and_draw` / `WidgetTree::drive_presentation`) returning `UiFrameReport` with `consumed_pointer` / `consumed_keyboard` gating. | Completed |

### Milestone 016 — Browser-Native AI Tooling (Completed)

| Stage | Scope | Status |
| --- | --- | --- |
| 016A — Offline `scene/json` Visual Inspector & Level Editor | Self-contained, zero-dependency `tools/scene-inspector.html` matching strict `scene/json` v1 & `gamorama5000.physics_body2d` (pan/zoom Y-up canvas, live schema validator, drag/snap/undo/redo, custom component preservation) plus Rust-verified `tools/sample_arena.json`. | Completed |
| 016B — Headless Replay Recorder & Offline Scrubber | Deterministic `ReplayRecorder` / `ReplayTrace` (`scene-json` JSON export) and zero-dependency `tools/replay-scrubber.html` timeline viewer with velocity vectors, motion trails, raycasts, event flashes, and jump-to-tick event log, backed by engine-generated `tools/sample_replay.json`. | Completed |

### Milestone 017 — Web / WASM Export

- `wasm32-unknown-unknown` target support for running Gamorama5000 2D games directly in browsers.

### Milestone 018 — 2D Gameplay Building Blocks

- `TileMap2d` rendering/collision helpers, 2D grid / A* pathfinding, and camera juice helpers (smooth follow, trauma screen shake, dead-zone clamping).

[Windows smoke check](../README.md#manual-windows-smoke-check)
