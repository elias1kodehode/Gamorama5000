# H009 accounting checkpoint

H008 sealed inputs reconcile. The H009 snapshot includes 28 closed incremental roots and excludes the ongoing H009 root starting 2026-12-13T10:41:28.161000+00:00. Validated deltas, scope tables and the report are under evidence/h009. The verified cumulative total is 1,221,148,397 processed tokens. The allowance discrepancy remains open. The next accounting assignment should resume at the excluded H009 root after its final telemetry closes.

## STUDIO-003 / A - baseline

On feature/physics-materials-and-impulses at ec50f90822f3a8a8614a3d14cc1bd22d289d3786, Elias committed both preceding Studios. Baseline cargo test --locked --offline --workspace --all-features passed 683, ignored 18. See evidence/studio-003. H009 records above and tools are independent. The old editor steps the same world it edits, including hardwired walls and marble. Keep ordered callback routing, retained controls, gesture sessions, transactional geometry checks and bounded prediction workers. Build fresh worlds in ID order from typed definitions for structural changes and Play to isolate tokens and exclude simulation caches. Stop drops the runtime. Next verify this workflow before persistence.

## STUDIO-003 / B - first playable sealed

evidence/studio-003/first contains source, 13 passing focused tests, native injected events, three client captures and executable hash. Launch cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --studio --windowed --trace. Three deterministic 600-tick runs gave 1495 prepared points each and matching transforms and velocities with fresh tokens. Windows pause at tick 755, Step to 756, restart and stop kept digest 0068e7a54c84db40 and two edits, followed by Undo. This checkpoint has fixed Add placement, two rows, basic properties and no persistence. Next generalize selection and gestures, then files and diagnostics. Preserve first/ without rerunning into it.

## STUDIO-003 / C-D - generalized authoring

15 focused tests passed including failed and successful group movement, history, ID reuse prevention, fractional grid and camera bounds. Seven creation presets, keyed pages and filter, selection, tools, panning, framing and snapping are connected. Native coverage for new controls remains. Group rotation pivots on the primary object. Group resize is deliberately disabled. Next add validated persistence, destructive-operation lifecycle and physics controls.

## STUDIO-003 / E - scene files

Production codec and UI New, Open, Save, Save As and deferred Close added. Focused suite 16 passed, including malformed, oversized and invalid files, unchanged active authority on failure and Unicode round trip with 600 matching ticks. Format uses typed tab-separated names and a bounded line grammar because scene-json is tied to ECS. Save requires applying or cancelling an inspector draft. Native file interaction and overwrite confirmation still need testing. Next inspector and overlays.

## STUDIO-003 / F - inspection and diagnostics

Added retained inspector tabs with typed number controls, world settings, runtime-only observations and optional overlays. Fresh pinned release examples passed benchmark/verify_studio_003.py physics including all six matrices, 6000 standard replay ticks, rotor and scalability comparisons. Existing 41 rotational rejections and 39 angular sensor gaps remain. Native preview showed actual event and timing data. Bounded preferences and prediction horizon added. Strict sandbox Clippy passed. Next fixtures, targeted tests, release measurements, end-to-end native verification, compatibility gates and handover.

## STUDIO-003 / G - integrated release

Five labs passed the production file path. 20 focused tests passed. Release observation ran 25 samples per size through 1000 bodies. Native injected workflow passed for group move, rotate, resize, snapping, placement, rename, save, simulation, reload, repeated Close, cancellation and hot reload. Digests matched before save and after reload. First pass suggests clearer inspector layout and feedback. Next refine interaction edge cases, verify a blank-document workflow, rerun native and gates, summarize distributions and package.

## STUDIO-003 / H - interim verification

The first full gate pass succeeded (692 all features, 546 default, 546 minimal, 415 headless). Native from-empty saved a platform, 2.5 kg circle and detailed tracking, rejected a missing directory, simulated contact and reloaded the same digest. Subsequent refinements stage draft saves through publication, add CCD and island overlays, protect recycled hierarchy rows and execute each Step once in event order. 23 focused tests and strict sandbox Clippy pass. These changes supersede the interim counts. Next rerun release workloads, native workflows, pinned replay and comprehensive gates on final sources.

## STUDIO-003 / H - final tested working tree

Final verification supersedes the interim counts and the Phase E draft restriction. Save now stages and publishes valid drafts only on success. 25 focused tests passed and the ignored release workload passed separately. All 15 compatibility gates passed, with 696 all-feature tests and doctests, 546 default, 546 no-default and 415 headless. Pinned output comparisons passed with existing CCD limits. Release 35caf5398408ce4df93cd9f2951b2fb1730f252d5e2c841e6c46bde7193d2769 passed injected editor workflows including saved-draft close and the separate native component stage after a script import correction. See evidence/studio-003/audit.json, performance.csv and native/. At 1000 spaced bodies full-group commit median was 34.898 ms, p95 37.080 ms. Track for STUDIO-004. Technical handover is ready for owner review. Remaining physical checks and limitations are in docs/STUDIO_003_ACCEPTANCE.md, including placement, display hardware, transient marks, storage interruption and GPU timing. No owner acceptance or commit claimed. Launch cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --studio. Regenerate the single verified archive with python -B tools/archive_studio_003.py. H009 boundary unchanged.
