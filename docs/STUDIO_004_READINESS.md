# Engine audit and Marbleworks5000 migration readiness

Status on 13 December 2026. The engine changes are ready for an independent audit. This is an internal assessment. No game or pinned game clone was changed. A future migration needs its own owner decision, revision comparison, baseline levels and gameplay acceptance. The game suggestions below are hypotheses. No assertion about the current game implementation is required to use them.

## Public API map and proposed experiments

| Verified engine capability and entry point | Proposed use in a future game trial | Acceptance check |
| --- | --- | --- |
| [Managed native window and input](NATIVE_INPUT_LIFECYCLE.md), run_presented_interactive_with_start, WindowControl | Centralize pause, focus loss, drag cancellation, wheel units, IME and close confirmation. Replace duplicate event handling where it exists. | A single click dispatches once at zero or many physics ticks. Focus loss cancels drags. Closing while dirty can be cancelled. |
| [Retained widgets](STUDIO.md), WidgetTree, Interaction, TextBuffer, [GCSS](GCSS.md) | Trial a level menu and score field alongside the legacy HUD. Keep a passive scroll panel and explicitly interactive child controls. | Verify Tab order, visible keyboard focus, keyboard-only dismissal, no input reaching the board through a modal, and high-scale clipping. |
| [Materials and impulses](PHYSICS_MATERIALS_AND_IMPULSES.md), RestitutionCombine2d | Compare the current bounce curve against world-level combination and per-collider coefficients. Use one center impulse for launch or an offset impulse for spin if replacing direct velocity adjustments. | Record speed, angle, energy, spin and landing at fixed ticks. Remove any duplicated rebound or kick before assessing parity. |
| [Geometry queries](PHYSICS_QUERIES_AND_CONTACTS.md) and [transactions](PHYSICS_TRANSACTIONS_ANGULAR_QUERIES.md) | Query placement and aiming against the actual board. Validate a complete proposed obstacle move in a fork before publication. | Include initial overlap, endpoint contact, filters, sensors, blocked pairs, rotations and stale IDs. A rejected placement cannot move any body. |
| [CCD](PHYSICS_CCD.md) and [rotational sweeps](PHYSICS_ROTATIONAL_CCD.md) | Enable selectively on fast dynamic marbles around thin rails and moving paddles. | Compare tunneling and accepted advancement. Fail safely on budget exhaustion. Record tick, work counters and rejection cause. |
| [Sensors and snapshots](PHYSICS_SENSORS_SNAPSHOTS.md) | Trial gate or goal observations as a replacement for frame-sampled overlap. Capture a snapshot for independent aim prediction. | Consume each committed crossing once, distinguish sensor gaps from misses, and reject old preview results after edits. |
| PredictionExecutor2d, submit_snapshot, PredictionTicket2d | Submit a bounded fork with the launch impulse and matching physical settings. Poll without blocking the UI. | Compare the predicted and actual path by tick. Change aim rapidly and cancel. No worker may mutate the live game. |
| [PhysicsRuntime2d](PHYSICS_INTEGRATION.md), [parallel geometry](PHYSICS_PARALLEL_EXECUTION.md) and [velocity islands](PHYSICS_PARALLEL_SOLVER.md) | Begin with serial stepping. Profile representative boards before enabling a caller-owned PhysicsExecutor2d. | Preserve tick digests, contact order and stable IDs while varying worker count. Budget simulation, prediction, drawing and input together. |

### Usage examples

Rust excerpts assume existing world-scoped handles, compatible error propagation and a caller that owns the gameplay command queue. For a fast launched body and a scoring gate, configure once at level construction.

```rust
world.set_restitution_combine(RestitutionCombine2d::Minimum);
world.set_body_ccd(marble, true)?;
world.set_sensor_continuous(goal_sensor, true)?;
```

Minimum is an experiment. Maximum remains the default. Apply a launch once at the intended simulation boundary. Choose the center or the point variant according to the intended torque. For example, a center kick is `world.apply_impulse(marble, [2.0, 0.0])?`. An off-center kick can use `world.apply_impulse_at_point(marble, [2.0, 0.0], point)?`. Do not send both for one launch. Continuous force uses the force API. Keep pending input when a presentation callback schedules zero ticks. A failed physics step does not undo earlier application commands.

For a managed tool, a safe picker can be used without exposing an HWND.

```rust
if let Some(path) = window.choose_path(FileDialog::Open("scene"), initial)? {
    // Stage the request. Resolve unsaved work and validate before replacement.
    pending_open = Some(path);
}
```

On Unsupported, offer path entry. See sandbox/src/studio/files.rs for deferred close, scene.rs for remapping and stale prediction rejection, browser.rs for keyed row recycling and the engine test suites for smaller API examples.

### API compatibility and coupling

The physics modules have focused guides and executable tests. The input and UI contract spans several files. Start with the links above and [the interaction contract](STUDIO_004.md#bug-ui-001). Use Widget::new and set capabilities for custom controls. Rust struct literals for Widget and PhysicsEditReport2d, or exhaustive destructuring, may need adjustment for added fields. Check selectors that assumed a list was a passive panel. No GCSS grammar, scene version, serial default, legacy UI entry point or physics expectation changed. Rebuild against the exact proposed revision.

World handles carry their world identity. A snapshot fork or reconstructed world needs remapping from game IDs. Keep simulation units and render coordinates separate. Renderer interpolation must never feed authoritative poses. Use the sandbox as an example application. Its typed Studio document, preferences, retained browser, experiment plan and status strings are private workflow choices. A game should consume the engine interfaces directly. A dedicated reusable game document crate or generalized browser API would need a second consumer and separate design review.

## Consolidated limitation inventory

This supersedes unresolved items in [001](STUDIO_ACCEPTANCE.md), [002](STUDIO_002_ACCEPTANCE.md) and [003](STUDIO_003_ACCEPTANCE.md) for audit triage. The original single-scene, manual-only manipulation, clipped toolbar, missing persistence and inspector background defects have subsequent implementations and regression evidence. The editor now has general selection, scene persistence, modal controls and integrated measurements. Older claims of comprehensive coverage should be read alongside the following boundaries.

| Origin and issue | Classification | Severity and migration consequence |
| --- | --- | --- |
| 004 passive hover and panel focus, stale inherited style, missing stationary post-picker click | Correctness defect, corrected | High if reproduced. Protect interaction, modal confinement and text-draft tests before adopting retained UI. |
| 001-002 unwrapped intrinsic sizing, content-driven containers, flex wrapping and full CSS compatibility | Unsupported feature | Low for a fixed menu. Verify localized labels and narrow windows. |
| 001-002 nested popup scopes, menu hierarchy, focus tooltips, notifications, generic tree and table models | Usability limitation | Low. Existing flat controls, disclosure and virtual rows cover simple menus. |
| 002 inspector cascade detail, transient edits, exact box subregions, hit-path display and lab parity | Usability limitation | Low for game users, medium for UI debugging. |
| 001-003 physical keyboard, clipboard, IME, touchpad, mixed DPI, display disconnect, repeated commands, contrast and compact layouts at extreme scales | Verification gap | Medium to high for owner input. Repeat on intended hardware. No comprehensive accessibility certification. |
| 001-003 bidirectional cursor behavior, full script shaping, OS accessibility tree and persistent monitor placement | Unsupported feature | High if required for release locales or assistive tools. Logical size and maximization are retained. |
| 002-004 full-tree cascade, dynamic resize and paged hierarchy, repeated copies and synchronous scene publication | Performance limitation | Medium. Budget full invalidations and file operations outside active gameplay. History and object limits are deliberate. |
| 003-004 one predicted trajectory, fixed page size, no general bulk property editor, no index overlay or full transient diagnostic capture | Usability limitation | Low to medium. Use explicit tooling if debugging many marbles. |
| 003-004 scene v1 is separate from game saves and generic ECS documents. Box and circle authoring only | Unsupported feature | High if treated as an automatic level importer. Design an explicit conversion and validate every ID. |
| 003-004 million-check clearance ceiling, dense scan remains quadratic | Performance limitation | High for editing thousands simultaneously. Failures are atomic. Do not partition a group silently. |
| Inherited CCD chronological, causal and search limits, 41 rotation rejections and 39 angular sensor coverage gaps in pinned cases | Performance limitation and verification gap | High for fast dense boards. Reject unresolved steps and inspect incomplete observations. Parity preserves these limits. |
| Independent-clock CCD, arbitrary polygon support, sleeping bodies, joint authoring and more scalable clearance indexing | Deliberately deferred research | Separate assignments. No implicit dependency on them for an ordinary game trial. |
| 004 discarded time, variable multicore scaling, full overlay draw cost | Performance limitation | High for a strict real-time guarantee. Measure advancement and frame tails on game workloads. |
| 004 earlier ten-minute executable, private memory growth, no allocator/GPU attribution or 30-minute run | Verification gap | Medium. Repeat on a quiet desktop, track live resources separately and extend if growth continues. |
| 004 Windows-only system picker, checkout-relative sample deployment, directory and metadata bounds, UTF-8 scene paths | Usability limitation | Medium for portable tools. Retain manual entry and package samples explicitly. |
| 004 unavailable drives, blocking OS calls, files changing during confirmation, power loss, hard-link volume support, extreme paths and permissions | Verification gap | Medium to high for project saves. No transaction across processes, directory durability or bounded network timeout. Verify target media. |
| 004 graphical thumbnails and file-management actions | Deliberately deferred research | Low. Header previews do not touch simulation. |
| 004 x86 runtime and non-Windows native runners | Verification gap | Medium. Windows x64 runtime, x86 SDK checks and Windows headless feature builds cover different properties. |

## Independent review checklist

1. Compare the working files identified in manifest.json against the owner baseline. Preserve historical H009 accounting and its excluded root. Verify the earlier records independently. This assignment does not revise those figures.
2. Check [decisions](DECISIONS.md), [dependency policy](ARCHITECTURE_DEPENDENCY_POLICY.md) and [licensing](DEPENDENCY_LICENSING.md). Diff Cargo.lock and the Windows feature list. Verify redistribution notices for the actual distribution. Audit each unsafe declaration, pointer, callback, owner and cleanup branch against the SDK. The narrow approval covers dialogs only.
3. Reproduce the [acceptance checks](STUDIO_004_ACCEPTANCE.md). Audit passive hit routing, invalidation, cancellation, publication races, stale worker generations and handle remapping. Review proposed versus unchanged geometry, check limits and error ordering. Require a single history entry per successful edit and none on rejection.
4. Require pinned physics equality and assess actual failed steps separately. Verify serial and parallel replay, sensor coverage and charge accounting. Recheck end-to-end latency and memory against representative levels before recommending a migration.
5. Treat changed physics results, invalid published scenes, unintended replacement, uncancelled manipulation, incorrect ownership, approval or licensing violations, and reproducible stale state as merge blockers. A board depending on a known sensor gap or rejected tick needs a resolution before its migration. Optional previews, advanced layout and speculative physics research are separate decisions. Independent review and physical owner checks remain outstanding.
