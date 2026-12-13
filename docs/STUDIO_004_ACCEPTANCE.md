# STUDIO-004 review guide

Start with [engineering measurements and dialog safety](STUDIO_004.md), [migration readiness and limitations](STUDIO_004_READINESS.md) and the [editor guide](STUDIO.md). The branch is feature/physics-materials-and-impulses. Elias committed STUDIO-003 as d0d0369f833b2da71c8a2b7d621bcce087b05f67. baseline.txt records the starting checkout. STUDIO-004 remains an uncommitted working tree. No game, pinned clone or H009 accounting changes. The review ZIP overlays that baseline and omits binaries. Its manifest identifies all payload files by path, byte size and SHA-256. Evidence paths below are relative to evidence/studio-004.

## Acceptance matrix

Verified means a specific automated or injected native path succeeded. Measured means a bounded experiment with the limitations in the engineering record. Open hardware and audit checks are separate from this engineering handover.

| Requirements | Assessment | Evidence and boundary |
| --- | --- | --- |
| 1-3 scope | Verified | baseline.txt, CHECKPOINT.md, REVIEW.md, Cargo.lock and Windows graphs. Only scoped owner-approved dialog features and unsafe Rust. |
| 4-9 BUG-UI-001 | Corrected and sealed | first/ before and after, first-hashes.txt, engine UI tests. Hover alone formerly changed the background. Clicking also focused the list. Corrected idle, hover and click captures are byte-identical. Tab and interactive child feedback remain. |
| 10-12 baseline and optimization | Measured and verified | baseline-group.log, candidate-group.log, profile-before.log and profile-after.log. Ordered clearance checks preserved. Full sparse gesture median 34.579 to 2.4127 ms at 1000. |
| 13-14 scaling and preview | Verified with limit | group-reference.log, group-matrix.log, differential.log, cold-batch.log and native/groups.log. 60 paired cases. A 4096 full selection still exceeds clearance work. |
| 15-16 retained UI | Measured | baseline-ui.log, candidate-ui.log, hit.log and latencies.csv. Faster hits and slower median full cascade at 10000. |
| 17-18 hierarchy and invalidation | Verified for implemented operations | Keyed pages, staged inheritance, 6000 point comparisons, full-reference styles and geometry. Bulk property UI and independent hierarchy sorting unsupported. |
| 19-23 real application and scheduler | Measured | workloads/, matrix.log, matrix-process.log, matrix-cases.csv and matrix-distributions.csv. 70 cases. Distinguish dropped time, ticks and rendering. Quiet controls omit per-frame counters. overhead.json and overhead-*.log compare the final release with extra probes. |
| 24 CCD exhaustion | Verified | Matrix case 65, runtime_rejection_rolls_back_and_can_restart, native/ccd-paused.png and groups.log. Responsive paused application at zero ticks. |
| 25-26 rendering and diagnostics | Measured with gaps | Matrix 50-65 includes overlays, contact tracking, offscreen view, authoring and host render probes. No GPU timing, independent cost for each text primitive or multiple simultaneous paths. |
| 27-28 resources | Measured | lifecycle.log, lifecycle-process.log and large_directory logs. 1000 cycles, bounded counts and 250 large gestures. No live allocation census. |
| 29 soak | Ten minutes verified | soak.log, soak-process.log, soak-cases.csv, soak-distributions.csv, totals.json. Earlier executable, exit zero, 601.607 seconds, 660 discarded ticks. Thirty minutes deferred. |
| 30 persistence | Verified on local Windows volume | Storage, browser and preference tests, native/failed-save.png, failed.png, overwrite.png, dirty-open.png, kept-draft.png. Sharing denial tested. No restored absolute coordinates or destructive drive tests. |
| 31-33 interaction | Corrected and sampled | UI tests, native/editor.png, light.png, object.png, selected.png, rejected-group.png. Focus outline, disabled treatment, row selection, explicit operation status and dashed previews supplement color. Isolated numeric Enter commits. Interdependent edits stay staged. No universal contrast or accessibility claim. |
| 34 window layout | Verified at DPI scale 1 | native/groups.log, compact.png, resized.png, light-browser.png. 800x600 through 3840x2160, narrow and wide, minimize and restore. Physical DPI transitions remain open. |
| 35 differential | Verified | 60 release configurations with 25 measured trials each, 160 cold/indexed comparisons, full-style reference tests, actual selection, history, poses and document digests. |
| 36 compatibility | Verified on host | gates/results.json, gates/*.log, replay/summary.json, replay/binaries.json, audit.json. Original expectations retained. |
| 37 native final | Verified by Windows injection | native/observations.json, events.log, groups.json, groups.log and components/. Editor Play, Pause at 240, Step to 241, Stop to zero, reload, runtime selection, large group, parallel configuration and close prompts. Lab scrolled 1752535.9 units. |
| 38-41 readiness | Prepared | STUDIO_004_READINESS.md and DECISIONS.md. Independent audit, owner checks and any migration remain future decisions. |
| 42-46 continuity and handover | Documented | Checkpoints, raw logs, commands, caveats, relative-path ZIP and verified manifest. No claim of physical acceptance or approval to merge. |
| Supplement 1 native dialogs | Verified on Windows x64 | sdk.log, sdk-rust.log, native/dialogs.json, browser.log and system-*.png. Ten owned operations including six cancellations and four clicks without pointer movement. Button-only OS captures avoid unrelated shell content. |
| Supplement 2-4 navigation | Verified with bounds | Samples, parent, folder, filename/title search, Recent, favorite folders, keyboard, click and double-click, header metadata and Unicode. native/large.json, large-page.png, large-search.png, reopen.png. Optional geometry thumbnails deferred. |
| Supplement 5 verification | Verified for listed workflows | native/browser.log covers new save, copy, Open, cancellation and overwrite cancellation. Second-process recent and failed dirty Open in reopen.log. 5002-entry native fixture and independent large-directory timings. |

## Build identity and validation

- Final ordinary release SHA-256 cd244b379f208cbb246399d188b07a117b3520734eaf4a069e35667bf32980f4. All five native modes and the 15 gates were repeated after correcting create-only publication for new system Save As paths. The matrix and soak have separate executable hashes in their process logs. They establish workload measurements on their recorded builds. The last sandbox-only change did not affect the physics examples.
- Format, workspace all-target check, strict Clippy all and no-default, debug and release builds passed. Workspace totals including doctests were 704 all-feature, 548 default and 548 no-default. Headless engine 417. Release physics integration 49, CCD 29, islands 5, input 17, native 5. These suites overlap. Preliminary clippy.log is superseded by gates/clippy-all.log and gates/clippy-none.log. PowerShell can label Cargo progress on stderr as NativeCommandError. Use process exit status and the individual gate logs.
- Byte-identical comparisons covered translation 384 rows, rotation 768 including 41 safety rejections, sensors 768, angular sensors 768 with 39 coverage gaps, prediction 120, observations 600 and 6000 material and impulse ticks. The causal rotation output also matched. Scalability matched all fields except step_ns for 546 rows in each of legacy and causal. Parallel solver and combined runs matched commit, digest, outcome, impacts, angular samples, batches and CCD work for 64 rows each. The audit checks the original pinned executable inventory where available, release identity, raw replay digests, scene digests, sealed hashes and group outcomes.

## Reproduction from the repository root

Launch the two native applications on a Windows desktop with a supported adapter. The default Studio launch is maximized.

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --studio
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --ui-lab --watch
```

Use a separate review checkout for remeasurement. Scripts replace evidence bearing the same names. Preserve the supplied ZIP and first/ before running any experiments. Do not rerun the before/after commands on a later checkout. Baseline group and style logs came from the owner revision using the same test filters as below. The stage and instrument scripts temporarily edit and restore named sources. Run them alone without concurrent builds or edits. After interruption inspect the source diff before building. The stage driver on the candidate should use the after argument.

```powershell
cargo test --locked --offline --release -p gamorama5000-sandbox --features text studio_release_workloads -- --ignored --nocapture
python -B tools/profile_studio_004.py after
python -B tools/compare_studio_004.py
$env:GAMORAMA_UI_MEASURE = "1"
cargo test --locked --offline --release -p gamorama5000-engine --all-features --lib style_and_layout_release_measurements -- --nocapture
Remove-Item Env:GAMORAMA_UI_MEASURE
cargo test --locked --offline --release -p gamorama5000-engine --all-features --lib studio_hit_matrix -- --ignored --nocapture
python -B benchmark/stress_studio_004.py
python -B tools/check_studio_004_sdk.py
cargo test --locked --offline --all-features -p gamorama5000-engine --lib dialog_sdk_layout_and_paths -- --nocapture
python -B tools/instrument_studio_004.py
python -B sandbox/tools/workloads_studio_004.py matrix
cargo build --locked --offline --release -p gamorama5000-sandbox --features text
python -B sandbox/tools/overhead_studio_004.py
python -B sandbox/tools/workloads_studio_004.py soak 10
python -B tools/analyze_studio_004.py
```

Capture the two UI test outputs as candidate-ui.log and hit.log under evidence/studio-004 when refreshing the CSVs. The reducer also requires the preserved baseline and profile-before logs. For an extended owner run use `python -B sandbox/tools/workloads_studio_004.py soak 30` in a separate copy to avoid replacing the ten-minute evidence. Use only trusted locally generated plans. The opt-in environment variable GAMORAMA_STUDIO_PLAN is intended for the workload runner.

The first workload creates target/studio-003/grid-*.scene for the editor script. The matrix generates scenes for groups. Leave the foreground window unobscured and avoid using the keyboard or pointer during injection. All work uses isolated preferences. The established pin under target/native-input-lifecycle/baseline is required for replay. Candidate examples are built by the release gate under target/physics-rotational-ccd/candidate-build/release/examples. Keep the pin intact. On a fresh host compare locally rebuilt identities separately from the recorded release digest.

```powershell
python -B benchmark/verify_studio_004.py gates
python -B benchmark/verify_studio_004.py replay
python -B sandbox/tools/verify_studio_004.py browser
python -B sandbox/tools/verify_studio_004.py large
python -B sandbox/tools/verify_studio_004.py groups
python -B sandbox/tools/verify_studio_004.py editor
python -B sandbox/tools/verify_studio_004.py components
python -B benchmark/verify_studio_004.py audit
python -B tools/archive_studio_004.py
Get-FileHash -Algorithm SHA256 evidence/studio-004/gamorama-studio-004-review.zip
```

## Physical owner smoke test

1. Run maximized. Hover and click inspector padding, then Tab and interact with a child. Check focus visibility, disabled controls, light and dark themes, wheel chaining and narrow-window scrolling.
2. Open Samples and double-click a scene. Cancel System twice and click again with the mouse stationary. Try Folder, a Unicode directory, Save As, overwrite cancellation, reopening a recent item and a moved favorite.
3. Type an invalid number. Verify opening a picker never applies it. Cancel a drag, switch focus during capture and try an obstructed group. Check one undo per successful gesture. Open a malformed copy with a pending draft. Close and cancel, then save on close.
4. Play, pause, step, apply a runtime impulse and Stop. Verify the authored pose and history. Compare diagnostic markings, selection and readable status without depending on hue.
5. Exercise a physical keyboard, local IME and trackpad. Use only a disposable clipboard fixture. Try mixed DPI, monitor removal, minimize and restore. Check the component lab and valid and invalid stylesheet reloads.

Suggested commit message is `Fix passive Studio routing, accelerate validated group edits and add owned scene navigation`. No commit was created.
