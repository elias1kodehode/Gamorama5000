# STUDIO-004 engineering record

## BUG-UI-001

The inspector used a list solely for overflow. Lists defaulted to focusable and the router used focusability for press, capture and activation. All geometric hits participated in hover. The theme explicitly styles list:hover and list:focus. The passive inspector now uses panel with the same class, clipping and scroll policy. Actual lists keep both rules. No selector or outline was removed.

Use Widget::new for default policies. A layout panel or label is a geometric target, shielding lower siblings. GCSS pointer-events controls targeting. Children retain their own targeting. Hover is direct only, so ancestor selectors match only the ancestor's own state. There is no implicit hover-within. Wheel events climb to the first scrolling ancestor with room and stop at a modal boundary. Scroll does not require focus. A passive click preserves focus and its keyboard modality, leaving drafts untouched. A real focus change still follows the field's explicit Enter and blur policy.

Widget.focusable enables focus and Tab. Widget.interaction separately controls hover, pointer focus permission, activation and drag capture. Set focusable and assign Interaction::CONTROL for an interactive custom panel. Activation without capture tracks the press for :active and requires a matching release. Keyboard activation respects activate and leaves field confirmation to the field. :focus-visible indicates keyboard focus, :focus includes both routes. Disabled ancestors suppress routing, :disabled and :selected describe local widget flags. Labels over an interactive surface can opt out of targeting. Construct widgets through new as direct Rust struct literals now need the interaction field.

Native fixture uses injected Windows events, 1180 x 700. Compare first/before-hover and before-click with after-hover and after-click. The pointer is inside the left padding. Before, the background changed and the click added an outline. After, the route trace has no hover, focus or capture there. Tab focuses Play and moving to Theme sets hover on Theme only. The original release lacks per-target trace instrumentation. See accompanying event logs, images and executable hashes.

## Release methods

All artifact names here are relative to evidence/studio-004. See [acceptance and commands](STUDIO_004_ACCEPTANCE.md) and [migration and limitations](STUDIO_004_READINESS.md). Baseline d0d0369f833b2da71c8a2b7d621bcce087b05f67 is the owner's STUDIO-003 commit. Windows 11 build 26300, Core i9-12900KF, 24 logical processors, RTX 5070 Vulkan, automatic Windows scheduling, locked release builds. Short trials include scheduler, allocator and cache variation. No fixed core placement or confidence intervals. Use raw logs to compare counts before interpreting time.

tools/analyze_studio_004.py computes sample medians and nearest-rank P95/P99/max in latencies.csv and the two distributions files. Times are ns except explicit seconds, micros and FPS. The group workload uses 25 timed trials after warm-up. Stage logs drop the first sample of each size and stage. The UI comparison excludes trial zero and uses 20 measured samples. P99 equals the maximum for these small sets. Use the longer lifecycle and frame distributions for tail estimates. No trimming of slow frames. Stage times nest and should not be summed.

## Group edits

The original spaced dynamic bodies with zero gravity reproduced the STUDIO-003 curve. These are end-to-end group_commit observations without stage probes. Values are ms, shown as median / P95 / maximum.

| Objects | Historical median | Fresh baseline | Candidate |
| ---: | ---: | ---: | ---: |
| 10 | 0.0207 | 0.0196 / 0.0273 / 0.0416 | 0.0151 / 0.0191 / 0.0192 |
| 100 | 0.3291 | 0.3330 / 0.3624 / 0.3647 | 0.0940 / 0.1080 / 0.1973 |
| 1000 | 34.898 | 34.579 / 35.6782 / 37.1079 | 2.4127 / 2.6587 / 2.8843 |

Historical 1000 P95 was 37.0796 ms. The fresh median improved 14.3 times and all 25 sparse candidate trials met 4 ms. This describes one release gesture on this computer. A prediction or a slow file operation can exceed that cost separately.

- Profile-before and corrected profile-after put clearance at 33.4171 and 1.4735 ms median respectively. Candidate proposal 83.2 us, clone 32, fork 60.7, lookup and patch 184.1, prepare 129.7, write rows 60.9, inclusive apply_edits 1706, rebuild 159.1, history 63.2 and publication including selection and invalidation 61. A repeated probe produced duplicate stage records in profile-duplicate-probes.log. It is excluded and retained for diagnosis. The separate small rotation originally crossed Tile 64. Its failure is in group-blocked-small.log. A turn away from the grid exercises success.
- The cold dense scan previously resolved every target through the draft lookup for each mover. At 8 or more geometric drafts, up to 16384 colliders, without a usable index, reserve a temporary array of exact final AABBs. Changed and unchanged targets use the same proposed lookup as before. In dense row order reject disjoint boxes, charging the original check including its work limit. Possible intersections still run existing clearance. Shape or reservation failure falls back to the original scan so precomputation cannot change the reported first error. Indexed queries retain their own candidate logic.
- At 1000 the same 999000 directed checks now have 999000 cheap bound rejections. Scratch vector payload 832000 bytes including about 32 KB extra for bounds. The new counter is PhysicsEditReport2d.bounds_rejections. Dense work remains quadratic. Skipping apparently rigid pairs could change existing overlap outcomes, numerical boundary cases, the first failing pair and work-limit rejection. Keeping the full validation also preserves the transaction on rejected edits. No persistent spatial index or history protocol changes.
- group-reference.log and group-matrix.log compare a build with the acceleration disabled against production. All 60 configurations agree on outcome, document digest, selection count, history and feedback. Per-trial assertions compare identities, poses, failed state, single release and undo. An additional engine test compares cold and indexed operation across 160 mixed trials. A stable comparison of blocked IDs matters even when a caller displays only a generic failure.
- Matrix sparse translation release medians in ms for 1, 10, 100, 256, 512, 1000, 4096 are 0.0032, 0.0097, 0.0747, 0.2606, 0.7563, 2.3395, 4.3309. The last is a **rejection** at the million-check limit. Moving 1 or 10 in 4096 succeeds at 1.8453 and 1.8784 ms. At 1000 dense translation / rotation cost 2.2144 / 2.2878 ms, mixed 2.2314 / 2.2512, deliberately blocked 0.451 / 0.5398. These time release only. See the family, tool and stage columns for every size and tail.
- A drag updates the proposed pose. Single-object advisory queries remain useful. Group motion previously performed an unused single-body advisory query. Removing it avoids misleading partial validation. A full fork, transaction and rebuild occur on release. Escape or capture loss cancels. Preview work uses revision checks and a bounded executor. At 1000 a separate prediction took 36.9 us to submit and 16.57 ms to wait to completion in the blocking benchmark. Interactive polling does not wait for that result.

## Retained UI

Reused STUDIO-002 style_and_layout_release_measurements. Medians in microseconds.

| Operation | STUDIO-002 | Fresh baseline | Candidate |
| --- | ---: | ---: | ---: |
| Layout 100 / 1000 / 10000 | 9.9 / 292.1 / 3612 | 11.35 / 283.95 / 3563.45 | 7.55 / 270.55 / 3842.2 |
| Full 10000 cascade | 10906 | 10842.1 | 12359.1 |
| Mostly clipped hit | 1.5 | 1.4 | 0.5 |
| Fully visible hit | 302.8 | 287.95 | 7.4 |
| Cached text | 0.2 | 0.2 | 0.2 |
| 1000 create and destroy | 703.3 | 692.35 | 683.9 |

No broad regression is evident on the recovered baseline. The candidate full cascade was 14% slower at median and large layout 8% slower. Cascade P95 moved from 13.1121 to 12.8389 ms and maximum from 13.7651 to 14.4162 ms. Full invalidation remains expensive. All-visible hit P95 fell from 294 to 7.4 us, maximum from 308.1 to 10. Clipped P95 fell from 1.8 to 0.7 us, max from 2.5 to 1.0.

Layout caches the clipped rectangle beside each visible ID, about 16 extra bytes per entry. The reverse scan still considers paint order and consults live widget state for plausible hits. It avoids thousands of scattered lookups on misses. Nested clipping, rounded bounds, modal filtering and capture retain their semantics. Maintaining another index during scroll and motion was unnecessary. The same-build hit matrix (30 trials of batched queries) reports reference / cached medians in us for best 0.04 / 0.02, worst 326.7 / 7.355, miss 308.65 / 5.24, moving overlap 0.05 / 0.035, modal 0.04 / 0.02 and scrolled 0.37 / 0.05. Movement can still require 2.914 ms of layout. Tiny averages are timer-sensitive.

The incremental reference test forced a complete cascade and checked computed values, clips and hit ordering. Dirty descendants now inherit staged parent styles in the same pass. Intrinsic text changes invalidate measurements. Paint-only style changes retain geometry. Fixed percentage widths on changing statistics avoid reflow during play. Check resolved and layout_nodes in the native CSV. Typical play has zero layout nodes at median. A changing gesture can still touch 189. Continuous themes or reloads are intentionally more expensive.

At 4096 logical objects the keyed hierarchy still uses eight recycled rows. Synchronization, focus, filter, page, selection and preview medians were 261.6, 227.9, 315.2, 140.8, 167 and 0.6 us. The fixed page bounds allocation independently of the logical scene. Reusing the existing row identity checks avoids acting on a stale press. Creation and deletion are included in lifecycle edit-load. Independent sorting and arbitrary bulk property editing are absent. No evidence justified a second virtual list implementation.

## Integrated measurements

The opt-in plan drives the real managed Studio window. It loads the version 1 documents under workloads through storage::load. Each exit-case checks the initial authored digest and zero experiment errors. Cases exercise 32 six-body stacks, a dense pile, the rotor, a factory with a rotating paddle, ramps, CCD marbles and a gate, a 1000-box authoring grid and deliberately exhausted CCD work. The visible editor runs alongside simulation. The predict cases deliberately contend with a separate authoring job during play. Normal Studio previews run during editing.

matrix-process.log identifies the instrumented executable by SHA-256. The temporary engine and sandbox probes add CPU input, step, collection, overlay, vertex, submit and present measurements. Callback time excludes the later GPU queue work. Submit and present are host costs. No GPU timestamps, scanout or compositor latency were obtained. Last-step solver counters are snapshots per callback. They must not be added as per-tick totals. matrix-cases.csv records per-case counts and medians. matrix-distributions.csv has sample counts, tails and maxima for each stage. Cases 66 and 69 suppress frame and solver lines while retaining timing probes. Their 60.01 FPS bracket 60.05 and 60.01 in the intervening logged cases. Display pacing masks small costs. This comparison cannot establish the cost of all probes.

The run took 118.662 s, 70 cases and 7066 callbacks. The 68 cases with frame records report 23688 attempted ticks, 23687 committed, one rejected, zero discarded and two unexecuted, 108.0004 s admitted and 107.825 s advanced. Advancing cases alone covered 107.6544 measured seconds, about 1.002x. First case 1.048x includes startup elapsed time. Do not divide simulation time by a total that includes edit, quiet and rejected cases. The native delta cap is 100 ms. Studio allows 12 ticks per callback, carrying the fractional remainder in billionths of a tick. Elapsed time beyond the native cap is absent from admitted time. No unbounded debt is carried. At 240 Hz a tick has 4.167 ms nominally and four ticks share a 16.667 ms frame with all other work.

Serial median world CPU times per tick in us. These are short scene evolutions. Different frequencies change contact history.

| Scene | 60 Hz | 120 Hz | 240 Hz |
| --- | ---: | ---: | ---: |
| Towers | 303.65 | 293.1 | 289.6 |
| Pile | 165.7 | 168.7 | 135 |
| Factory | 39.1 | 26.1 | 10.55 |
| Rotor | 19.95 | 14.85 | 3 |

Towers at 240 Hz, median world us without / with prediction. Serial in this sweep was 281.7 / 276.5.

| Workers | Geometry | Velocity islands | Both |
| ---: | ---: | ---: | ---: |
| 2 | 265.25 / 272.55 | 270.7 / 282.45 | 287.1 / 276.8 |
| 4 | 264.5 / 268.25 | 257.4 / 276.7 | 264.6 / 252.65 |
| 8 | 265.8 / 267.7 | 272 / 253.3 | 258.4 / 278.5 |
| 12 | 343.4 / 277.5 | 275.9 / 259.25 | 262.85 / 311.9 |
| 16 | 284.6 / 305.2 | 259.7 / 269.95 | 268.1 / 260.5 |
| 24 | 271.7 / 297.6 | 256.45 / 302.6 | 273.5 / 263.5 |

Parallel points peaked at 384 on independent work. A connected pile can fall back to serial. Scheduling and prediction contention can reverse small advantages. Keep serial available and measure a representative level before choosing a pool. Worker count cannot solve exhaustion of the CCD work budget. Case 65 achieved about 60.25 FPS with zero simulation advancement. The failed tick rolled back, Studio paused with feedback and the UI continued. The native group run exercised Restart and Stop. runtime_rejection_rolls_back_and_can_restart compares body state and authored data.

### Drawing and diagnostics

- Pile cases 50 through 58 isolate median overlay CPU us. Off 0.4, centers 21.8, velocity 13.5, collider outlines 243.5, points and normals together 17.9, impulses 16.7, CCD 0.4 without active witnesses here, island links 10.7 and all 316.9. Mixed factory with all overlays cost 95.6 us. Dynamic marks depend on actual observations. The pile witness number cannot predict an impact-heavy scene.
- With overlays off, pile detailed contacts disabled / enabled gave 129.6 / 133.05 us world time and about 0.1 us collection. Labels and drawing are measured separately. Sensor transitions and statistics remain part of the configured scene. Individual sensor-only, text, grid and rounded-control costs were not isolated.
- Case 60 selection and drag used 30990 vertices, median canvas 802.4 us and callback P95 1.7591 ms. Offscreen / fitted 1000 objects used 606 / 6828 vertices and 110.3 / 202.3 us canvas. Existing clipping already cuts submitted geometry. No renderer changes were justified. Frame recording includes controls, panel clipping and text. Native large-window checks demonstrate layout, not separate GPU throughput at 4K. Studio draws one prediction path.

## Sustained operation and lifetime

The interrupted session lost live supervision. The child run itself **finished**. soak-process.log records SHA-256 f0db2e36e327ef0f6c62a210dd81817b4ddf0b396ceb0101abd47c46742715a0, the last periodic process sample at 599.721 s and exit 0 at 601.607 s. soak.log has 50 matched start/end cases and 35432 frames, including exit-case 49. This earlier release predates the final browser and lacks the extra matrix probes. The final release separately exercised file handling. A 30-minute run was deferred.

Ten rounds of 15 s towers, 15 s pile, 15 s factory, 12 s rotor and 3 s authoring gave 118263 attempted and committed ticks with zero rejections and no experiment failures. Simulation advanced 567.867 s during 570.575 s of advancing cases (0.9953x), 570.698 s admitted. **660 whole ticks were discarded** in cases 27, 33, 38, 46 and 47 (119, 119, 60, 358, 4). Case 46 reached 0.9005x at 49.65 FPS. Median of case median intervals 16.626 ms. The worst case P95 was 99.706 ms in authoring case 39. Desktop usage and concurrent work were uncontrolled. No single cause can be inferred from process samples. Workload transitions reset runtime state. This test does not certify uninterrupted real-time behavior.

- Private memory by one-minute median rose from 355.13 to 358.52 MiB in minutes one and two, then reached 360.87 and 360.95 in minutes nine and ten. Working set went from 155.52 to 159.73 MiB. Threads and handles peaked at 40 and 642 in the samples, ending at 28 and 614. Peak observed active and queued predictions were one each. History stayed empty in this workload, recent observations peaked at 193 entries. A slowing increase is compatible with resource warm-up, allocator retention or some retained state. Process data alone cannot separate them. No heap attribution or proof of leak freedom.
- lifecycle.log covers 1000 cycles including 250 large gestures, fresh handles, document equality, history, widget count, queue bounds, invalid and valid styles, tabs, resize, modal, editing, prediction and transport. The test process peaked around 13.30 MB working and 7.89 MB committed. In ms, resize median / P99 / max 3.114 / 5.158 / 15.125, tab 0.985 / 1.832 / 4.374, theme 1.687 / 2.730 / 4.159, modal 0.487 / 0.893 / 1.056, edit-load 0.322 / 0.907 / 1.204, transport 2.733 / 4.466 / 9.268. The initial directory generator hit an NTFS hard-link limit. stress-link-limit.log documents setup failure. Independent files replaced that fixture.
- Document replacement swaps validated worlds. Old handles cannot be reused across worlds. Stop drops the runtime and its foreground executor. Immutable snapshots and fork data can outlive the UI via outstanding predictions. Ticket cancellation and revision checks prevent obsolete publication. Studio's executor allows two workers and two queued jobs. History retains up to 128 undo documents subject to 65536 object records. Retained rows are recycled, text layouts capped at 512, current tick information replaces older observations. Scene files are bounded at 4 MiB. Render surfaces and caches follow the window lifecycle. Process peaks include driver allocations. Repeated adapter recreation and live GPU allocations were not traced.

## Windows dialog safety

Approval is limited to owned Windows file and directory dialogs. No new crate, version, lockfile or licensing change. Only Win32_System_Com and Win32_UI_Controls_Dialogs were enabled on windows-sys 0.52.0. The existing Shell feature supplies flags. The implementation lives in crates/engine/src/application/native/windows/dialogs.rs. WindowControl::choose_path accepts a FileDialog and a borrowed Path, returning io::Result<Option<PathBuf>>. Other platforms return Unsupported. Call from an interactive managed window callback. Cancellation preserves the browser and manual path.

1. A window-thread Rc keeps the registration alive. A registration check precedes use of the borrowed owner HWND. The dialog owns its own controls. Rust never frees that HWND. No native mutable state borrow spans synchronous modal dispatch. Studio cancels gesture and UI capture. The runner cancels drag and releases native capture. Focus loss can invalidate the last pointer location. Only the next actual client left-down supplies signed coordinates if missing. No click is synthesized. The browser restores field focus. A modal cannot apply an unfinished gesture or silently validate a number.
2. Null reserved argument and STA initialization on the calling thread. Every successful [CoInitializeEx](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex) including S_FALSE constructs one guard whose Drop calls CoUninitialize on the same thread. Failure, including an incompatible apartment, returns an error without uninitializing someone else's reference.
3. [OPENFILENAMEW](https://learn.microsoft.com/en-us/windows/win32/api/commdlg/ns-commdlg-openfilenamew) is zero-initialized with no hook or custom template. Size, owner, folder, filter, default extension and exclusive output buffer are provided. Strings remain live and NUL terminated. Filters are double terminated. Paths reject embedded NUL or initial length at least 32768 UTF-16 units. Output must be nonempty and terminated within capacity. Rust owns all these buffers. Open requires a file. Save As requests overwrite confirmation and suppresses a test create. The caller requests preservation of the working directory. [Common dialog failure](https://learn.microsoft.com/en-us/windows/win32/api/commdlg/nf-commdlg-getopenfilenamew) immediately queries CommDlgExtendedError on the same thread. Zero means cancel.
4. The pinned bindings gate two shell exports behind an unavailable Shell_Common feature. The module declares only SHBrowseForFolderW and SHGetPathFromIDListEx with the system ABI and opaque PIDLs. The repr(C) BrowseInfo contains eight pointer-spaced fields, including a nullable system callback, pointer-width LPARAM and writable iImage. Pass a mutable pointer since the shell writes output. The 260-unit display buffer, title and immutable initial path outlive every callback. The callback only sets the initial selection synchronously on BFFM_INITIALIZED. It has no allocation, panic or ownership transfer.
5. [SHBrowseForFolderW](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shbrowseforfolderw) returns a caller-owned PIDL or null. Null is treated as cancellation because this API offers no equivalent extended-error distinction. A nonnull item is used for one bounded path conversion, then CoTaskMemFree exactly once **before** testing success or allocating the returned Rust string. No return path between acquisition and release. Conversion failures report an error. SDK /Zs C++ static assertions compare declaration types, callback, widths, alignment and every offset on x86 and x64. sdk.log and sdk-rust.log pair these with the native Rust test (64 bytes, alignment 8, offsets 0 through 56 by eight). x86 had header verification only. Allocation ownership was inspected in code and exercised on success and cancellation. No heap fault injection was performed.

## Files and browser

The shared modal uses the production WidgetTree, GCSS, TextBuffer and keyed row activation. Six rows cover the current page. A generation and index identify a press. Navigation clears old selections and double-click state. Backspace goes to the parent from a row. Two clicks on a matching row within 520 ms or keyboard activation open it. The worker starts on demand with one-slot request and response channels and a replaceable pending request. It checks cancellation between entries, drops stale work and owns one directory index. Worker shutdown drops channels without joining a potentially blocked filesystem call.

Enumeration visits at most 131072 entries and indexes up to 32768 directories and regular .scene files. Directories sort first. Metadata reads up to 2048 bytes for visible rows and title searches, cached in the current index. The header supplies a title, object count and version. The filesystem supplies bytes and UTC day. Advisory text may be incomplete or stale. Failed headers are printable and full validation is mandatory on Open. Static graphical previews were deferred to avoid competing with navigation. No preview advances physics or mutates a document.

The 5002-result release directory test had 189 widgets, initial 8.27 ms, page 699 in 3.33 ms, first filter requiring uncached metadata 453.96 ms elapsed with largest measured UI update 0.168 ms during that query. A subsequent cached title query took 3.35 ms. Filesystem latency varies. In a separate injected native run a fixed wait was inadequate. The verifier waits for selectable row focus. Its Unicode directory had 5000 scenes plus a malformed scene and a filtered text file. A second process verified saved places and reopened file4999.scene. Failed dirty Open retained the original pose, name draft and zero history after Discard. See native/large.json, large.log, reopen.log and related PNGs.

The browser sidecar is best effort, capped on read at 256 KiB. It stores absolute paths outside scene files. An unavailable drive, missing path or invalid preference produces a default or an error. Directory enumeration is asynchronous. Confirmation, sidecar writes and actual document I/O remain synchronous. Old favorites can point to moved objects. Samples use the checkout asset path. Non-Unicode OS names are outside the scene path contract.

All routes use the same [scene transaction](STUDIO_SCENES.md). Opening checks for unsaved work before replacement. Save materializes a valid candidate, writes an exclusive temporary sibling, syncs it, and publishes before updating history and file association. The STUDIO-004 build relied on the picker for replacement confirmation and checked destination existence on return. FINAL-001 moved confirmation to Studio and uses create-only publication before authorization. Existing destinations are replaced through same-directory rename after consent. There is no external-writer lock during the picker. Tests exercise exclusive sharing denial, missing parents, bad destination types, malformed or oversized data, moved paths, invalid preferences, overwrite and unsaved cancellation. No deliberate power interruption, unplugged drive, ACL modification or disk exhaustion.

## Instrumentation control on the final build

A separate sequence compared the ordinary release and the matrix probe build in ordinary / probed / probed / ordinary order on the same 240 Hz tower scene. Each process ran a one-second quiet case followed by a four-second logged case. Both builds retain the experiment callback clocks. The extra probes include input, physics, overlay and host render logging. The later Save As correction is outside this workflow. Each time array in overhead.json lists median, P95, P99 and max ns.

| Run | Frames | Committed | Discarded | Callback median / P95 / P99 / max (ms) |
| --- | ---: | ---: | ---: | --- |
| Ordinary 0 | 241 | 963 | 0 | 1.3257 / 1.6024 / 1.8794 / 3.0431 |
| Probed 1 | 241 | 963 | 0 | 1.3968 / 1.5778 / 1.8387 / 2.9309 |
| Probed 2 | 241 | 963 | 0 | 1.3928 / 1.7205 / 2.0273 / 2.9949 |
| Ordinary 3 | 235 | 948 | 12 | 1.3447 / 1.6282 / 1.9629 / 3.9789 |

The mean of the two callback medians increased by 59.6 us (4.46%). The variation in tails and the small sample of processes limit causal interpretation. The last ordinary run had a 105.2273 ms interval with 100 ms admitted, 12 completed and 12 discarded in one frame. The callback itself took 3.9789 ms. The initial reducer asserted zero discards after the process exited and lost that run's process CPU and total wall sample. The recovered record uses null for both. Its frame data and both exit-case markers are complete. The revised reducer explicitly counts discards while continuing to reject failed or unexecuted ticks. All four raw logs are included. This is independent of the earlier soak.
