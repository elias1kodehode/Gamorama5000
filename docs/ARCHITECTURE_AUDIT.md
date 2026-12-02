# Architectural independence audit

H005 examined revision `066b93c7918fcb0c0700debc991afc5e9ddd781d` on Windows x86-64. This report describes the implementation at that revision. The companion dependency policy is a proposal awaiting approval.

## Executive assessment

Keep the production engine unified for milestone 011. ECS, transforms, input and timing compiled from exact source with other engine modules absent. An adapted physics core also compiled and ran without ECS. Physics and scene integrations have high coupling for their stated jobs and have substantial headless coverage. The current Cargo package still builds native graphics dependencies for every engine feature combination, including console-only consumers.

The main avoidable coupling is a public asset error variant that pulls in the texture module even for filesystem-only use and propagates to sound-file loading. The optional profiling code also connects CPU serialization to the renderer source file and shares types in both directions. The native audio cycle is different in purpose: retaining the backend session and sample stores together protects teardown. No observed result calls for a production crate split before the first playable. See [isolation results](../evidence/h005/isolation/status.json) and the [proposed policy](ARCHITECTURE_DEPENDENCY_POLICY.md).

## Package and platform boundary

| Package or body of code | Actual responsibility and direction |
| --- | --- |
| `gamorama5000-engine` | Single production library and feature owner. Direct dependencies are winit, wgpu and pollster, plus approved optional codecs, serialization and Kira. |
| `gamorama5000-sandbox` | Application composition and demos. Depends on the engine and always requests `scene-json`. Additional features forward to the engine. |
| `gamorama5000-benchmark` | Workload generation, samples and native/CPU reports. Depends on the engine and always requests `profiling`. |
| `gamorama5000-ecs-experiment` | Separate dependency-free workspace member. Historical ECS comparison code, with no production caller. |
| Historical investigations | Physics studies live under `investigations/` and use their own documented runners. Audio lifecycle and health feasibility tooling under `experiments/audio/` uses isolated candidate snapshots. These procedures are outside the production member graph. |
| `third_party/kira-0.12.6` | A path patch for the approved version with adopted lifecycle and health changes. Kira's CPAL feature activates native output in the engine's audio graph. CPAL is transitive and Kira exposes its backend adapter internally to the engine. |

Cargo metadata returned 299 packages and 786 dependency records across target predicates. Each package edge retains dependent and resolved dependency IDs, package kind and target predicate. Windows is the verified target. Winit's event-loop constraints, wgpu's adapter and display negotiation, and Kira/CPAL's output thread lifecycle involve the platform. The native audio module is excluded on `wasm32` and native open has a platform-specific branch. Cross-target builds were outside the observed verification. [Root manifest](../Cargo.toml) · [Package graph](../evidence/h005/cargo/package-graph.json) · [Cargo feature graph files](../evidence/h005/cargo/) · [Approved licensing](DEPENDENCY_LICENSING.md)

## Inventory and resource ownership

The engine root publishes the named ECS, physics, scene and assets modules, plus feature-gated audio and profiling. It forwards selected application, drawing, input, texture and transform types from private modules. The inventory indexes 99 Rust files, including test-only files, and identifies module declarations. The renderer consumes two WGSL files through `include_str!`. Application code owns the decision of which systems to use. [Engine facade](../crates/engine/src/lib.rs) · [Inventory](../evidence/h005/graphs/source-inventory.json)

| Responsibility | Module placement, API and owner |
| --- | --- |
| Application lifecycle | Private `application.rs`. Public `run` and `run_with_textures` take engine configuration and callbacks. Internal `Application` owns the event loop state, input, deadline state, drawing state, renderer and application callback state. |
| Window management | Part of `application.rs`. Window kept in an `Arc`, with the renderer obtaining a safe owned surface handle. `WindowConfig` and `ApplicationError` form the public native boundary. |
| Input | Private `input.rs`. `InputState`, `Key`, and `MouseButton` are forwarded. Translation from winit belongs to the application module. A callback borrows input immutably and the engine clears transitions. |
| Timing | Private `timing.rs`. `UpdateTiming` owns paced deadlines and elapsed-time clamping. The callback receives a standard-library `Duration`. Physics scheduling has its own fixed-step policy in `physics/runtime/schedule.rs`. |
| Math, transforms and cameras | Private `transform.rs` implements public `Transform2d` and `Camera2d`, with no third-party math package. Physics has internal `f64` Y-up vector math in `physics/geometry/math.rs`. Render coordinate mapping lives in drawing/transform code. Presentation units and Y-axis conversion are owned by the physics integration. |
| ECS | Public `ecs` namespace with selected types forwarded from private children. `World` owns archetypes, typed columns, entity allocation and component registrations. `Entity` is opaque, world-scoped and generation checked. `CommandBuffer` is application-owned. Typed queries use Rust borrows over the world and validate conflicting query access. |
| Scene document | `scene/document.rs`, `identity.rs`, `error.rs`. A generic `SceneDocument<P>` owns authored entities and payload records. Persistent `SceneEntityId` values are distinct from live `Entity` handles. |
| Scene activation | `scene/codec` and `scene/instance`. `SceneCodecs<P>` registers typed ECS codecs. `instantiate` builds a fresh `SceneInstance` with a `World` and authored-to-runtime bindings. `scene/physics.rs` owns the physics-specific staging adapter. |
| Scene serialization | `scene/json` under `scene-json`. Parses and writes typed JSON documents with limits and file persistence. Only this facade and the conditional physics JSON adapter require JSON types. |
| Physics core | `physics` owns `PhysicsWorld2d`, handles, collider storage, narrow/broad phase, events, queries and solver state. Body and collider IDs are distinct, world-scoped and opaque. Scratch and reports support deterministic headless use. Narrow-phase math and collision caches remain internal. |
| Physics runtime integration | `physics/runtime` owns ECS `World`, `PhysicsWorld2d`, fixed-step scheduler and entity/body associations. Its callbacks borrow tick operations, while presentation transforms are converted at this boundary. `scene::physics` stages this runtime through a crate-internal constructor. |
| Drawing and geometry | Private `drawing`, `geometry`, and `sprites` record draw commands and expand them into projected vertices, then preserve submission order across adjacent compatible batches. Public `Draw2d` receives engine-owned values. |
| Graphics backend | Private `rendering.rs` and `rendering/sprites.rs`. Renderer owns wgpu instance, surface, device, queue and render resources. Surface format, draw calls and recovery stay in the backend. CPU vertex serialization also lives in this source file. |
| Asset paths and loading | `assets.rs` validates portable paths and bounds filesystem reads. Feature-gated `assets/png.rs` provides a CPU decoder and an application-owned `TextureAssets` cache. `audio/files.rs` reuses the managed path and bounded read via `audio-files`. |
| Texture ownership and caching | Private `texture.rs`; `TextureHandle` is opaque and tagged by renderer owner. `TextureRegistry<'_>` is a constrained borrow of the active texture store and GPU context. The renderer owns GPU resources. The asset cache records identity and metadata and uses the registry to upload. |
| Audio core and assets | Feature-gated public `audio`. `AudioSystem` owns bounded sound/voice slot stores and mix state. Sound and voice handles use owner tokens and generations. PCM storage uses shared Kira frames internally. Disabled output supports asset ownership without opening an output device. |
| Native audio | Private `audio/native.rs` for non-wasm targets. Kira owns CPAL-backed tracks and output. A process-wide permit protects one session, and the closing slot retains the session and stores until teardown confirmation. Engine-owned health and shutdown types describe backend state to callers. |
| Diagnostics and profiling | Public `profiling` when enabled, plus some subsystem-local diagnostics. The observer crosses application and renderer. `CpuProfiler` calls production geometry and serialization without starting graphics. ECS storage diagnostics, collision and step reports and audio health expose subsystem-owned measurements. |

Source locations for the principal cross-system relationships are in the [manually verified source edges](../evidence/h005/graphs/source-verified.json), [public API edges](../evidence/h005/graphs/public-verified.json) and [runtime relationships](../evidence/h005/graphs/runtime-verified.json).

## Dependency graphs and matrix

There are four separate layers of evidence. Cargo metadata describes the package resolver. The lexical graph describes module references to local modules and external foundations. The manually checked public graph records type and ownership contracts callers can see. The runtime graph records who actually creates, lends or drives resources. Every arrow points **from dependent to dependency**. Runtime arrows indicate coordination or ownership, and need not establish a direct Cargo edge.

| View | Files |
| --- | --- |
| Workspace and native foundations | [Workspace diagram](../evidence/h005/graphs/diagrams/workspace.mmd) · [Package graph](../evidence/h005/cargo/package-graph.json) |
| Engine source | [Graphics view](../evidence/h005/graphs/diagrams/production-render.mmd) · [Headless systems view](../evidence/h005/graphs/diagrams/production-headless.mmd) · [Source edge records](../evidence/h005/graphs/source-edges.json) |
| API boundary | [Public API diagram](../evidence/h005/graphs/diagrams/public-api.mmd) · [Manually verified graph](../evidence/h005/graphs/public-verified.json) · [Lexical candidates](../evidence/h005/graphs/public-candidates.json) |
| Runtime ownership | [Manually verified runtime graph](../evidence/h005/graphs/runtime-verified.json) |
| Proposed layers | [Layer diagram](../evidence/h005/graphs/diagrams/proposed-layers.mmd) · [Owner-review policy](ARCHITECTURE_DEPENDENCY_POLICY.md) |

The [full matrix CSV](../evidence/h005/graphs/matrix.csv) and [machine-readable matrix](../evidence/h005/graphs/matrix.json) use **I** for a detected implementation relationship, **P** for a verified public contract, **R** for verified runtime coordination, **O** where at least one recorded reference is conditional, **S** for Rust as a shared foundation, and **.** for no evidence. The conditional mark alone does not establish that all references share the same feature.

| Dependent ↓ / dependency → | ECS | Physics core | Physics runtime | Scene model | Textures | Graphics/renderer | Profiling |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ECS | . | . | . | . | . | . | . |
| Physics core | . | . | . | . | . | . | . |
| Physics runtime | IPR | IPR | . | . | . | . | . |
| Scene codecs/activation | IPR | . | . | IP | . | . | . |
| Scene physics | I | I | IPR | I | . | . | . |
| Asset paths | . | . | . | . | IP | . | . |
| Graphics/renderer | . | . | . | . | IR | . | IO |
| Profiling | . | . | . | . | . | IO | . |

### Extraction and uncertainty

The scanner resolves indexed, explicit `use` leaves, nested imports, aliases, simple crate-root forwards, relative paths and qualified references. It tracks inherited features and straightforward `cfg` scopes, skips test source files in the production graph and records conditional annotations. Package roles and versions come from Cargo. The conservative public-header scan finds explicit type mentions, and the curated public and runtime records check representative source locations. Unresolved entries are reported separately. In Rust, module inclusion and name forwarding affect what the compiler builds. The algorithm retains that information in inventory and in facade edge records, with a separate implementation graph for cycle analysis.

The tool has no compiler name resolution, macro expansion, trait dispatch or control-flow analysis. Glob exports, inner module aliases, shadowing, cfg-generated modules, grouped re-exports and handwritten macro token trees can leave missed or ambiguous edges. Cfg annotations are evidence of references conditional in source, including mutually exclusive conditions. They are not a proof that any combination builds. Examples, tests and production code that share a file can still need manual inspection. There is no numerical quality score. [Scanner and reproduction notes](../experiments/architecture-audit/README.md)

### Strongly connected components and metrics

After separating child namespace forwards, the application ↔ profiling and renderer ↔ profiling relationships form one detected feature-gated component. The application consumes profile types and profiling re-exports the profiled entry points. Rendering writes samples, and CPU profiling imports `VertexBytes` from the renderer. These are real collaborations and can be assembled with a narrower instrumentation boundary if needed. Native audio ↔ audio core is the second component. The core owns a private native output variant, and the native module uses the core's mix, errors, health and retained stores. The output contract is a review concern if replacing a backend, while ownership and shutdown are coherent in the current module family.

File-level components include normal ECS storage/queries, physics internals, drawing, scene codecs, and audio siblings. `scene/mod.rs` forwards document and activation APIs from one namespace. Since model source has no reverse use of the activation implementation, that namespace is not a behavioral scene-model cycle. None of the observed components require a Cargo package cycle. [SCC data](../evidence/h005/graphs/cycles.json) · [Profiling imports](../crates/engine/src/profiling.rs#L9) · [Native teardown ownership](../crates/engine/src/audio/native.rs#L14)

The table below shows a few subsystem nodes from the 34 distinct directed, non-self internal pairs. Fan-in and afferent coupling (`Ca`) count distinct dependent subsystems. Fan-out and efferent coupling (`Ce`) count distinct targets. Instability is `Ce / (Ca + Ce)`, with `N/A` for a zero denominator. Optional source edges are included and external packages, facade forwards, test references and public header candidates are excluded. The API size proxy counts lexical declarations marked plain `pub`; items in private modules contribute and impl repetitions may contribute. It does not measure API reachability or maintainability.

| Subsystem | Ca | Ce | Instability | Declared-public proxy |
| --- | ---: | ---: | ---: | ---: |
| ECS | 3 | 0 | 0.0000 | 50 |
| Physics core | 2 | 0 | 0.0000 | 142 |
| Physics runtime | 1 | 3 | 0.7500 | 62 |
| Scene model | 3 | 0 | 0.0000 | 32 |
| Scene physics | 0 | 6 | 1.0000 | 16 |
| Application/window | 1 | 6 | 0.8571 | 6 |
| Graphics/renderer | 2 | 3 | 0.6000 | 2 |
| Audio core | 2 | 2 | 0.5000 | 62 |

[Complete metrics](../evidence/h005/graphs/metrics.csv)

## Independence experiments

### Cargo feature independence on Windows

Engine-only locked offline compilation passed with each listed combination. Counts are distinct resolved `cargo tree -e normal` package labels for Windows, including the engine itself. Build dependency roles and licenses use separate inventory counts. A no-default *workspace* build still enables scene JSON through the sandbox and profiling through the benchmark. Engine-only selection is necessary to exercise the genuinely lean feature set. There is no explicit engine `default` feature group.

| Engine flags | Extra functionality | Normal package labels |
| --- | --- | ---: |
| no default features | ECS, math, input, timing, in-memory scenes, physics including integration, window/renderer, textures, managed paths | 84 |
| `audio` | PCM, mixing, spatial playback and supported native output | 94 |
| `audio-files` | Audio plus audio-file decoders | 106 |
| `asset-png` | PNG decode and texture cache | 92 |
| `scene-json` | Scene JSON tools and physics JSON codecs | 90 |
| `profiling` | Engine-owned profiling APIs | 84 |
| all five features | All supported feature families | 120 |

Each includes wgpu, winit and pollster. An audio build without `audio-files` skips Symphonia. A native-window-free caller still incurs the Cargo graphics graph, unless it uses an isolated source subset. [Tree evidence](../evidence/h005/cargo/features.csv) · [Locked validation logs](../evidence/h005/validation/)

### Compile-time and runtime isolation

Each harness copies tracked source at the audited revision. The crate-root wiring is generated. The exact cases keep copied production files byte-for-byte unchanged. Every other edit refers to exact removed text, recorded in per-case manifests. Test data are copied by hash, and third-party rlibs come from the existing locked Cargo build. Each test executable reports discovery and tests run.

| Case | What was verified or blocked |
| --- | --- |
| Foundations, exact | Transforms, camera, input and timing compiled without third-party libraries or any other engine subsystem. Twenty unit tests and an external camera/transform probe passed. |
| ECS, exact | ECS alone compiled and passed 55 tests with three historical ignored observations. An external probe registered a component, spawned and read it, and deferred despawn. |
| Physics namespace, exact | Compilation failed without ECS and transforms because `physics/mod.rs` unconditionally includes the runtime integration. |
| Physics core, adapted | Removing the runtime declaration let the core compile and a public lifecycle executable pass. The unchanged events test module still requires the integration. Removing only that test module declaration yielded 34 passing core tests. |
| Physics runtime, exact | ECS + physics + transforms compiled and ran 109 unit tests with three historical observations ignored. No rendering, native window or audio source included. |
| Scene namespace, exact | Compilation failed without ECS and physics because the namespace includes both integration paths at baseline. |
| Scene document, adapted | Removing activation/codec declarations and re-exports and the physics adapter left document, identity and validation. Ten tests and an external authored document edit passed. |
| Scene activation, exact | Full scene namespace + ECS + physics + transforms compiled and ran 140 tests with four skipped historical observations, with no native resources. |
| Scene JSON, adapted and integrated | Adapted standalone document/JSON library compiled. JSON tests include activation coverage and failed in that minimal case. Exact integrated source passed 165 tests with five ignored. |
| Asset filesystem, exact and adapted | The asset-only library failed with PNG disabled due to `TextureError`. With exact textures linked, seven tests passed. Removing the error variant and its display/error-source arms let five path validation and IO tests pass using no external crates. |
| Drawing, exact | Drawing + transforms alone failed due to texture handle references. Adding exact texture source and locked wgpu let 38 drawing/texture tests run without a window or GPU initialization. |
| PNG, exact | Managed paths, textures and PNG compiled with codec and GPU libraries available. Fourteen tests passed with no native window. CPU decode is exercised independently at runtime. |
| Audio, exact | Audio compiled with Kira and without any other engine source. Nineteen tests passed with four ignored. External disabled-output construction succeeded. |
| Sound files | Exact audio and asset sources without textures failed at the same error variant. After the asset error adaptation 27 tests passed and four were ignored, with explicit Kira and Symphonia artifacts and no engine graphics module. |
| Graphics and native window | A complete graphics/window driver requires platform resources and was covered by locked builds and existing tests. Native graphical interaction, output endpoint connection and cross-target behavior were not re-run in H005. |
| CPU profiler | The locked mixed CPU benchmark completed 2,236 measured samples without opening a window. Each used 100 commands, 2,376 vertices and 57,024 serialized bytes. The source path imports `VertexBytes` from the renderer during compilation. This was a runtime independence smoke check. |

See [final isolation logs and manifests](../evidence/h005/isolation/), [earlier unsuccessful harness runs](../evidence/h005/isolation-v3/), and [reproduction instructions](../experiments/architecture-audit/README.md). Initial probe mistakes and missing linker search paths are preserved as harness failures and were corrected in later runs. A successful exact test with external rlibs verifies that build and source selection only. It does not claim that those libraries were absent from the link search path or that a platform backend would behave identically elsewhere.

## Public API and ownership

The app callbacks and public input, drawing and texture signatures use engine-owned types. GPU device, queue, surface and texture binding details are private or crate-visible. Plain `pub` declarations inside `rendering/sprites.rs` and `audio/native.rs` do not make those private backend modules reachable to consumers. The reviewed public exception is the deliberate `serde_json::Number` and `Value` re-export. These types let clients author JSON payloads conveniently. Cargo feature unification may still change serde_json behavior. The supported features and `arbitrary_precision` limitation already appear in the scene architecture. [Public facade](../crates/engine/src/lib.rs) · [GPU internals](../crates/engine/src/rendering/sprites.rs#L16) · [JSON type aliases](../crates/engine/src/scene/json.rs#L63) · [JSON feature contract](SCENE_ARCHITECTURE.md#json-wire-format)

Runtime owners and lifetimes are strong boundaries. ECS entity IDs, physics body and collider IDs, audio sound and voice handles, and texture handles carry opaque type or owner information. Their types resist accidental mixing at compile time. Same-type foreign or stale handles are checked at runtime. Scene persistent IDs resolve through instance bindings. The explicit two-world physics coordinator owns the association, and scene-specific access to `PhysicsRuntime2d::with_ecs` is crate-scoped and does not read ECS storage internals. The GPU registry limits the initialization borrow, and the cache tags its handles with a renderer owner. [World and ECS ownership](../crates/engine/src/ecs/world.rs) · [Physics runtime fields and constructor](../crates/engine/src/physics/runtime/mod.rs#L224) · [Scene instance ownership](../crates/engine/src/scene/instance.rs#L16) · [Texture registry](../crates/engine/src/texture.rs#L78)

Process-wide state is scoped by function. The ECS, physics, audio-slot and texture counters issue ownership tokens, with stores still instance-owned. The native audio permit and closing slot are functionally significant globals. A session that cannot confirm shutdown transfers the native owner together with voice and sample stores. The permit stays with the native owner, and the closing slot is reclaimed only after confirmation. H005 inspected those paths and verified the archived 010C.1 manifest. Prior release runs covered controlled abandonment and panic timing. Physical device removal and restart remain unverified. Preserve the permit, final release acknowledgement and bounded work if redesigning the backend. [Audio owner and collector](../crates/engine/src/audio/native.rs#L14) · [Previously observed backend results](AUDIO_BACKEND_HEALTH.md)

## Proposed automated checks

The experimental checker identifies observed core-to-integration and cross-domain references, explicit backend re-exports, suspicious public headers and changes to reviewed subsystem components. It emits source locations, reports errors under proposed rules, warns for reviewed SCCs, and records unresolved names separately. The baseline has zero proposed errors, two reviewed SCC warnings and 21 unresolved signals. Fixtures include allowed and prohibited directions, root forwarding, aliases, cfg and test scope, re-exports and direct public path candidates. Adopt as an advisory check first. Use Rust privacy, compiler tests and feature-specific CI to enforce stronger properties where practical. No checker is installed in CI. [Fixtures](../experiments/architecture-audit/test_audit.py) · [Checker output](../evidence/h005/graphs/checker.json)

## Crate separation

| Option | Enforcement and test implications | Delivery and ownership trade-offs |
| --- | --- | --- |
| A. Existing layout | Rust privacy and borrow rules remain enforced. Cross-module architectural direction and feature independence remain mostly conventions. Existing workspace tests cover integrated behavior. | No migration cost. Continue delivering games quickly. Headless consumers continue compiling graphics packages. New integrations can expand dependencies quietly. |
| B. One crate, clearer boundaries | Add reviewable relationship checks and smaller internal visibilities where justified. Keep compiler-backed feature, ownership and headless smoke tests. Keep facade conveniences while making implementation imports explicit. | Recommended. The best-supported changes are local. Keep current resource owners and avoid simultaneous feature, module and API migration. Some edges remain a matter of policy and review. |
| C. Extract independent cores selectively | Cargo would forbid dependency cycles across extracted packages. ECS and physics core could be built and tested independently with small dependency graphs. Integration depends on core; the existing engine facade can re-export public types. | The experiments support feasibility. ECS is the easiest candidate. Physics needs runtime/test separation and a cross-crate visibility audit. Asset paths have a small demonstrated blocker. Selective extraction may be worthwhile for a measured headless build need or a standalone consumer. |
| D. Broad multi-crate engine | Finer compiler-enforced package boundaries and feature selection. Every cross-crate adapter needs suitably visible types and stable direction. | Highest coordination and migration cost. A renderer/backend, codec/resource and audio boundary split must account for platform handles and teardown. An editor and 3D might expose better seams through actual use. No current need justifies this migration before a game. |

For option C a concrete future direction is `game/editor → engine facade/runtime → ECS core + physics core + transform math`. Scene activation and physics adapters remain on the runtime side. Transform math can stay with the facade during ECS or physics-only extraction because neither core needs it. Avoid moving independent coordinate or ownership contracts into a shared crate until multiple consumers need the same contract. Cross-crate use may require explicit public accessors where `pub(crate)` is currently sufficient. Crate boundaries may help incremental rebuild locality, but no cold-versus-incremental comparison was measured. Optimization and code-generation effects, including inlining and LTO, depend on compiler settings and benchmarks. This audit did not measure runtime speedup from any crate separation.

## Prioritized findings

| ID and severity | Evidence and consequence | Response, complexity and timing |
| --- | --- | --- |
| H005-01 Medium · asset paths | [AssetErrorKind](../crates/engine/src/assets.rs#L198) contains `TextureError` unconditionally. Exact asset/audio-file isolation fails without it. This also couples public filesystem error handling to renderer types. | Consider a graphics-specific upload error, or feature-own the variant as part of a reviewed public error change. Small implementation and test work, with API compatibility review. Defer until a headless asset consumer or API stabilization makes it useful. |
| H005-02 Medium · engine package | [Engine manifest](../crates/engine/Cargo.toml) retains graphics in all seven feature trees. This affects build and platform dependency footprint for headless consumers. | Measure release package size and clean/incremental builds for a concrete tool. Evaluate selective extraction or deliberate headless features if needed. Medium effort. Defer beyond the first playable unless a concrete consumer is blocked. |
| H005-03 Medium · profiling | [Application sample types](../crates/engine/src/application.rs#L13) and [CPU profiler](../crates/engine/src/profiling.rs#L9) bind observer, app and renderer in an optional cycle. CPU geometry benchmark source pulls in the renderer's serializer location. | If profiling grows, separate sample/serialization primitives from native observer entry points while preserving the public facade and benchmark behavior. Low to medium effort. Can be deferred. |
| H005-04 Low · integration namespaces | [Physics runtime declaration](../crates/engine/src/physics/mod.rs#L72) and [scene namespace](../crates/engine/src/scene/mod.rs#L27) compile integrations even for core-only users. JSON and event test suites include integration assertions. | Prefer consciously separate integration tests or a seam when headless packaging becomes a priority. Medium effort if extracting, small if documenting only. Defer. |
| H005-05 Low · JSON portability | [Public Value/Number contract](../crates/engine/src/scene/json.rs#L63) makes downstream feature unification relevant. This was an approved, recorded trade-off. | Keep the existing feature warning. Before wider editor/plugin use decide whether to formalize compatible feature combinations or add an engine-owned payload boundary. Small documentation effort and potentially medium API change. |
| H005-06 Informational · ECS and physics ownership | The isolated ECS and adapted physics core passed; handles and borrows already preserve ownership and integration consumes available APIs. | Preserve these boundaries. No action before milestone 011. |
| H005-07 Informational · native audio | [Permit and abandonment slot](../crates/engine/src/audio/native.rs#L14) are coupled to the retained native owner and core stores. This ensures the slot and release lifecycle remain coherent. | Preserve the protocol. Use controlled native and failure-path tests if any future changes alter the ownership model. |
| H005-08 Low · policy visibility | Lexical checks see common direction regressions, but the crate can legally compile new implementation references introduced through other module paths. | Owner may approve advisory use during architecture reviews. Low effort. No production pipeline requirement before milestone 011. |

No critical or high finding was demonstrated. The public backend boundaries specified by existing documentation held in the inspected source. Findings about future build and API evolution are proposals.

## Verification and next phase

Locked workspace formatting, compilation, strict Clippy, tests, doctests and debug and release builds passed on Windows. Across harnesses, the all-feature run reported 379 passing unit/integration tests and 34 passing doctests with 10 ignored. The no-default workspace run reported 339 passing unit/integration tests and 31 passing doctests with six ignored. The separate engine-only no-default test run passed 210 unit/integration tests and 30 doctests with four ignored. H001 verified 16,875 files, 3,864 directories and 459,296,312 bytes. The dependency audit verified 299 locked identities, current license classifications and both Kira patches and combined replay. The protected-path and historical checks are recorded in the final evidence manifest. Test and benchmark observations preserved from prior assignments are labelled historical. [Final validation](../evidence/h005/validation/manifest.json) · [Audit reproduction](../experiments/architecture-audit/README.md)

**Recommendation:** continue to milestone 011 after external review with the current engine organization. Use the first playable to validate the seams between authored data, ECS, physics, rendering and audio. Revisit headless build costs when a real command-line tool or editor workflow needs that packaging. Keep the proposed policy advisory until the owner approves its direction, exceptions and adoption.
