# 011A external review handoff

## Baseline and scope

Started and finished at `7c73295d77ef83c84d21355ee5aebcaecdd699ae` on main. H006 was committed. The index and tracked-file diff were empty at preflight, continuation and final verification. The 011A research files are untracked. The prior review is preserved locally in `evidence/011a/previous-review.md`. This assignment covers architecture research and isolated executable probes. The recommendation awaits external review and owner approval.

## Recommendation and required conclusions

1. **Current limitations.** One logical client rectangle defines camera visibility, geometry and HUD placement. Cursor events, updates and redraws can sample different metrics. Picking needs a declared view, resize policy and event-associated mapping. The renderer targets only the full native surface.
2. **Recognized spaces.** Physics, local object, game world, camera, virtual viewport, logical client, physical client, target pixels/UV, NDC, UI, and event-time pointer space.
3. **Conversion ownership.** Pure camera and mapping math own projection and inverse. Application integration prepares the metrics snapshot, physics integration translates scale and axes, and renderer uses the snapshot to set GPU state.
4. **Independent policies.** Reference extent and camera define visibility. Target dimensions define pixel density. An explicit UI anchor and layout scale define placement. Changes to one policy need only rebuild the parts that depend on it.
5. **Initial policies.** Preserve legacy full-window logical mapping, add fixed-aspect fit, and prepare the seam for fixed-height expansion. Fill, stretch and width expansion have specified mathematics and can follow a real consumer.
6. **DPI and resize.** Snapshot actual physical client size and scale in one generation. Invalidate on resize/scale transitions and reprepare if a surface recovery observes new metrics. Skip drawing and picking on unusable extents.
7. **Direct rendering.** Retain the direct-to-surface path, with fit via viewport and scissor. It supports the first playable at native density without an intermediate attachment.
8. **Offscreen conditions.** Use a bounded target for fixed internal pixels, authored effects, editor embedding, thumbnails or a measured variable-resolution requirement. The copy confirmed fixed and resize-following targets.
9. **Pixel-perfect display.** Choose a stable target, integer physical fit and nearest composition. Handle too-small explicitly. Configure source-texel filtering, sprite alignment, camera snapping and native UI alignment as separate choices.
10. **Pointer conversion.** Capture physical position and generation at the event. Use the corresponding last successful application-side view and camera inverse for world picking. Apply a separate UI layout inverse and route UI first.
11. **Outside positions.** Express unavailable, outside panel, bar and inside outcomes. Keep an explicit unclipped conversion for captured drags. Bounds are half-open.
12. **Interpolation ownership.** Keep history in physics runtime integration using the scheduler's admitted remainder and the last two committed endpoints. The renderer consumes a read-only sample. Independent draw cadence requires an approved draw opportunity.
13. **Discontinuities.** Reseed both endpoints at teleport, spawn, reset and resume. Drop history on destroyed, stale or rebound handles. Preserve last successful state on failure and collapse history across dropped time.
14. **Independent UI.** Use native-density window or panel layout. Compose the world first when offscreen, then draw the overlay on the surface with its own clipping and input policy.
15. **Resource limits.** Keep targets renderer-owned. Validate actual device/format limits and aggregate checked bytes before staging allocation. Count candidate, active, in-flight retirement and future depth/resolve cost. Review the proposed 128 MiB cap separately from immutable asset textures.
16. **Subsystem independence.** ECS, physics core, document loading, input state and camera math do not need native graphics. The application composes their capabilities. The experimental proof used a copy of the existing engine and its lock.
17. **Editor and multiple views.** Preserve panel offsets, view identity, explicit camera and target dimensions. Multiple camera policies, input routing and independent surfaces fit that direction. Defer generalized orchestration until a second consumer.
18. **Future 3D.** Physical viewport, scissor, target limits and presentation generation carry over. Projection matrices, depth and ray picking belong to 3D-specific camera/rendering layers.
19. **Smallest initial architecture.** One pure mapping, one explicitly chosen camera/view, one coherent client metrics generation and the existing direct renderer. Add native overlay layout and bound picking state for the first game.
20. **Next implementation assignment.** 011B is pure viewport arithmetic, immutable metrics/mapping values, geometry and picking invariants, and legacy/fit tests. Start after owner approval.
21. **First-playable gate.** Complete 011B–011D for fixed arena, coherent click handling, native direct output and legible timer, currency and shop controls. Keep physics arena dimensions in meters.
22. **Deferred work.** Dynamic resolution, general multi-view/multi-window, GPU profiling, rich text/widget UI, post-processing, HDR, MSAA, production pixel art modes and redraw interpolation require narrower follow-ups. Native pass prototypes inform those choices.
23. **Unverified assumptions.** Mixed-DPI transitions, production click latching, native minimize/fullscreen testing, device-loss/budget-failure stress, strict native integer fitting and perceptual interpolation quality remain open. GPU execution and scanout latency were not measured.

## Evidence and approvals

The mapping and interpolation experiments were recovered with reproducibility records. The native prototype needed a verified isolated rebuild. Its earlier executable printed the ordinary CPU benchmark report, and that attempt is retained. CPU timings describe the host, including acquisition and presentation overhead. Readbacks show actual rendered surface content before the OS compositor. Both observed displays used DPI scale 1. Native pointer markers in the captures used reproducible synthetic coordinates. Numerical round trips are tested for fractional DPI.

Formatting, release compilation, strict Clippy and the standalone suites passed. Production has six controlled shared-sprite benchmark runs and ten focused scheduler/runtime tests. Historical H001 verified 16,875 files, 3,864 directories and 459,296,312 bytes. The regenerated dependency and licensing inventory matched 299 locked identities. Prior evidence seals and the protected path checks are in `evidence/011a/validation.json`. `evidence/011a/manifest.json` records bundle-member digests and the locally retained raw capture hashes. The compact ZIP uses lossless PNGs for viewing the same PPM RGB pixels and includes raw measurement CSVs, renderer patch source and command logs.

Owner decisions are the initial fit/legacy API, policy for input against stale presentation, UI anchor defaults and text approach, strict integer behavior below target, budget and fallback for optional targets, and whether to approve a separately paced interpolation draw path. No milestone implementation was started.

Reproduction instructions and the full proposal follow with complete experimental source. The source trace and archived measurements provide exact baseline references.
