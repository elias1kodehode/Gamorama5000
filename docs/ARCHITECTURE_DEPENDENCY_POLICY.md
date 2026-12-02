# Proposed architectural dependency policy

**Proposal awaiting project-owner approval.** H005 evaluated the policy experimentally. Adoption and any production changes require a separate decision.

## Direction and responsibilities

A dependent points to the dependency it uses. Higher layers generally coordinate lower layers. Shared contracts and intentional adapters need explicit ownership more than a strict vertical hierarchy.

| Layer | Responsibilities | Intended dependencies |
| --- | --- | --- |
| 5. Applications | Sandbox, benchmarks, games and future editor. Own gameplay, data selection, rendering submissions and application-specific schemas. | Engine public feature APIs and approved application dependencies. No lower-layer dependency on an application. |
| 4. Integration | Application loop, scene activation, ECS/physics synchronization, physics scene binding, asset/resource adapters. | Core APIs and the narrow backend or resource context required by the integration. |
| 3. Engine systems | ECS, physics core, scenes, drawing, inputs, timing, coordinates, audio state and platform adapters. | Rust, engine-owned contracts and approved foundations for each responsibility. Native adapters may share a bounded ownership protocol with a core. |
| 2. Foundations | Rust and approved window, graphics, audio, codecs and serialization libraries. | Their platform contracts and approved dependency graphs. |
| 1. Platform | Operating system, graphics adaptors, audio devices, and filesystem. | Backend initialization and OS services remain within responsible subsystems. |

[Layering diagram](../experiments/architecture-audit/diagrams/proposed-layers.mmd)

## Relationships to preserve

- ECS owns identity, storage, queries and structural changes. Keep graphics, physics, audio, scene activation and application lifecycle out of ECS.
- Physics core owns simulation, geometry, queries and event data. ECS synchronization, scheduling and presentation conversion belong to physics runtime integration. Keep the Y-up physical conventions and logical drawing conventions independently owned.
- Authored scene documents own identities and payload records. Codecs and activation may depend on ECS. A JSON adapter may specialize payloads, and a physics adapter may depend on activation and runtime. Preserve staging and owner checks when these boundaries move.
- Drawing consumes engine transforms, colors and texture handles. The renderer consumes drawing commands and owns graphics state. Keep gameplay, authored-scene activation and physical simulation out of both.
- Input state and monotonic timing stay independent of platform-specific code. Application window integration translates input, paces callbacks and drives presentation. Apps compose sound and gameplay from their own captured state.
- Audio owns samples, voices, mixing and listener/source configuration. Native output belongs to its backend adapter, with state shared only where required by the session lifecycle. Sound-file loading may consume managed filesystem reads and approved codecs.
- Managed paths and bounded reads belong to asset core. PNG decoding can be consumed as CPU-side bytes. Texture caches and native uploads own their graphics integration and renderer-scoped metadata.
- Public resource access uses typed handles, constrained borrows or explicit snapshots. Use Rust visibility and lifetimes to enforce the useful part of the boundary. Keep winit, wgpu, Kira and CPAL implementation types private. Intentional interchange types such as the existing JSON value aliases have a documented feature contract.
- Runtime profiling needs subsystem observations and exact geometry and serialization. If it expands, consider stable internal sample types separate from native entry points and keep experiment workload generation in the benchmark.

## Proposed prohibitions and reviewed cases

Introduce a checker review for new core-to-integration edges, ECS dependencies outside its foundations, renderer dependencies on gameplay or simulation, foundational input or transforms using native adapters, and backend type leaks. Require source context for an exception and review any new cycle at subsystem granularity. A facade forwarding names does not by itself imply a behavioral cycle.

| Existing case | Proposed treatment |
| --- | --- |
| Application/rendering/profiling cycle with `profiling` | Advisory warning. Existing named component is reviewed for comparison. Revisit if spread or if a CPU-only package is needed. |
| Native audio/core cycle with `audio` on supported native targets | Advisory warning and deliberate ownership exception. Keep token, backend owner, retained voices/samples and confirmed teardown together. Do not replace it with independent lifetimes without native evidence. |
| Asset error exposes engine-owned `TextureError` | Recorded existing debt. The desired direction leaves headless paths free of graphics. Review a separate error contract before making a production rule. |
| Public JSON aliases | Deliberate current exception to preferring engine-owned payloads. Preserve the supported feature contract and document downstream feature unification. |
| Integration code in public `physics` and `scene` namespaces | Preserve compatibility. Review source separation if extracting; integration-to-core coupling is expected. |
| Test and benchmark cross-subsystem coverage | Keep distinct from production coupling. Prefer a separate isolation test when proving core independence. |

## Enforcement options

Rust already enforces crate dependency acyclicity, visibility, type identity and borrow constraints. Cargo selects feature graphs, with additive unification. Neither mechanism enforces subsystem direction inside this production crate. Keep the experimental checker opt-in while establishing its precision. It provides deterministic proposed policy errors, reviewed cycle warnings and unresolved lexical signals. Source reviews and compiler-backed probes remain necessary for macro, cfg, trait, re-export and public reachability limitations. A package split would provide compiler enforcement at the selected seams, at the cost of a public integration contract and build layout migration.

No dependency or feature change follows from adopting this document alone. Decide separately whether to adopt an advisory check, change an existing API, or split a subsystem. [Policy data](../experiments/architecture-audit/policy.json) · [Current audit](ARCHITECTURE_AUDIT.md)
