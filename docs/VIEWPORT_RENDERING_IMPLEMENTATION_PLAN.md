# Viewport and presentation implementation plan

**Proposal awaiting external review and owner approval.** 011A is research. Each implementation assignment needs approval against its listed scope. The plan keeps the existing engine crate and dependency set.

## Required before UltraMegaPang

### 011B · Pure view mapping and picking contract

**Objective and prerequisite.** Translate approved 011A policy into a window-free mapping used by both drawing and input. Review coordinate naming, initial fit/legacy policies and which view owns the camera.

**Scope and API.** Implement a pure map from validated client metrics, one panel, camera and reference extent. Start with legacy logical and fixed-aspect fit. Fixed-height uses the same seam and can be included if independently tested. Give the inverse explicit inside, bar, outside and unavailable outcomes. Keep the current Camera2d forward and inverse functions. Expose a small engine-owned value for the mapping, with no GPU or native event types. Specify float conversion and half-open bounds.

**Validation and risks.** Port the 011A expected cases and generated invariants to ordinary Rust tests. Exercise a noncentral panel, extreme aspect, fractional scales, invalid extents, stale generations, and a math-level screen-to-world round trip. Review the difference between continuous mapping and the physical rectangle used to rasterize. First review checkpoint is the public signatures, rounding rule and tested invariants. Completion means the pure map handles the arena and compatibility cases with a single inverse.

### 011C · Native direct view and input integration

**Objective and prerequisite.** Render the 011B map to a real client and route a press to the displayed view. Requires an accepted 011B contract.

**Scope and API.** Add an opt-in presentation entry point. Use one observed metrics generation per prepare, reprepare for a changed/recovered surface, retain the last application-side successful presentation, and carry native-neutral pointer event positions and generation IDs. Use viewport/scissor for direct draw and keep opaque texture handles, original callback ordering and legacy mode behavior. Bound event and snapshot retention. Use an explicit opt-in native overlay drawing scope. No automatic world culling or simulation coupling is required.

**Validation and risks.** Test platform-neutral invalidation and event ordering, delayed redraw, multiple cursor motions around a press, and failed acquisition. On Windows inspect windowed resize, odd and tiny sizes, maximize, minimize/restore, same- or mixed-DPI monitor moves as available, fit bars and cursor selection. Verify default apps and benchmark results on the old path, including ordered alpha layers and shared-texture sprite batches. First review checkpoint is one demonstrable direct view whose rendered geometry and picking use the exact same mapping. Completion includes 800 × 600 fit and valid native hit testing across supported resize cycles. Same-DPI relocation and fractional arithmetic alone leave a mixed-DPI validation gap.

### 011D · Minimal native HUD and menu presentation

**Objective and prerequisite.** Provide legible timer, currency and shop controls at native output density on top of the direct arena. Requires the 011C overlay and input scopes.

**Scope and API.** Choose a first-party text approach or seek separate approval for a font dependency. Provide minimal text metrics, anchors, clipping, UI scale and UI hit boxes. UI can anchor to the content rectangle or window. Keep editor widgets, text editing and layout framework out of this checkpoint.

**Validation and risks.** Verify formatting, legibility and agreement of visible bounds with hit rectangles under scaling. Test menu capture inside and outside the world panel. Review font source/licensing, visual screenshots, and a reference scene rather than game-specific behavior. Completion is a usable HUD and simple interaction demo with direct arena rendering.

## Optional branches after the direct-view checkpoint

| Candidate assignment | Objective and prerequisite | Scope and API impact | Acceptance and review checkpoint |
| --- | --- | --- | --- |
| 011E · Offscreen world and native overlay | Support fixed internal resolution when asset direction or post-processing warrants it. Requires 011C and an approved attachment budget. | Renderer owns a bounded LDR target, sampleable view, compositor and explicit nearest/linear sampling. Start with fixed target, integer-fit refusal or explicit downscale, and existing native UI. Relative scale can be a follow-up. | Validate colors, pixel alignment, GPU allocation and recovery fallback, fixed-target reuse, and native UI/picking against direct. Review resource limits, cleanup and measured pass costs before public expansion. |
| 011F · Optional interpolation | Smooth independently paced draw samples if movement warrants it. Requires a runtime capture contract and an explicit draw opportunity. Can start from latest-pose parity without 011E. | Add consecutive committed pose history in runtime integration, sample using admitted remainder and expose a read-only draw-time pose. Account for bounded catch-up, pause, edits, slot reuse and failures. No simulation, contact or ECS storage redesign. | Test discontinuities and last-success semantics, then measure real redraw cadence, visual stepping and latency. Review runtime snapshot and redraw contract separately before changing cadence. |
| 011G · Presentation laboratory | Make approved features diagnosable together once the core steps land. | An isolated sandbox mode or a separately approved diagnostic application. Compare policies, resolutions, camera, DPI, picking, overlay anchoring and timing. | Review on representative screens and report unsupported platforms. The experiments in 011A provide the starting probes. |

The preparation gate for the first playable is 011B–011D with a fixed-arena map, a verified native direct path, input from the displayed view and a usable screen-space HUD/menu. Latest authoritative pose is a starting policy. Strict pixel art or production interpolation can become prerequisites if the owner makes either an explicit visual goal. Fullscreen policy controls, GPU timestamp queries, dynamic resolution feedback, cameras per pass, split screen, multi-window orchestration, material and lighting pipelines, editor UI and 3D depth/picking remain separately motivated work.

The research handoff asks the owner to approve the opt-in versus default API, initial policy set, anchor and bar behavior, event snapshot semantics, the optional target budget and below-target behavior, and the draw-time interpolation policy before their respective assignments.
