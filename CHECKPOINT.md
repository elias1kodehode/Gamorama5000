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

## STUDIO-004 / intake

Started from clean d0d0369 on feature/physics-materials-and-impulses. Baseline saved in evidence/studio-004. Owner approves Windows-only unsafe Rust and extra windows-sys 0.52 features exclusively for owned file and folder dialogs. Next reproduce BUG-UI-001 and verify the first correction. All new checks pending.

## STUDIO-004 / A sealed / BUG-UI-001

Verified baseline and corrected native release screenshots and traces in first/. UI tests 32 passed, 1 ignored. See docs/STUDIO_004.md. Fresh baseline-ui and baseline-group logs retained. Next profile authoring, implement integrated measurements, dialogs and browser, then run remaining gates.

## STUDIO-004 / B and D / live soak

Profile-before isolated 33.398 ms clearance at 1000. Cold batches now precompute final AABBs with ordered checks and fallback. Removed unused multi-preview query. Candidate stage probes repeated after fixing duplicate probes, see profile-after.log. Native smoke exercised prediction, authored gestures and budget rejection. Started 10 minute native soak via workloads_studio_004.py soak. Next Windows boundary and retained browser, additional differential measurements, lifecycle and gates.

## STUDIO-004 / recovery / sealed files intact

All 17 first checkpoint hashes verified. Recovered 50 soak cases and clean process exit at 601.607 s, including periodic samples through 599.72 s. Earlier native run succeeded with seven picker cases. SDK inspection identified writable iImage, now passed an exclusive pointer. Added stationary re-click checks. Partial selection rotation correctly collided with Tile 64, so rotate out of the grid for a successful fixture. Original log saved. Next repeat native and matrix, full validation pending.

## STUDIO-004 / native picker verified

MSVC /Zs Windows SDK 10.0.20348.0 headers passed x86 and x64 signature and layout assertions. Release passed 10 owned dialog operations, four stationary follow-ups without cursor movement, cancellation, focus, capture, Unicode, samples, recent, favorite, title search, invalid version and overwrite cancellation. See native/dialogs.json. Differential release runner currently testing reference and candidate. Next lifecycle, UI, rendering, matrix, final gates.

## STUDIO-004 / matrix and regressions

Completed matrix log with 70 native cases in 118.66 s. Cold and warm randomized transactions agreed over 160 iterations. All 60 reference and candidate group cases matched. Corrected fresh 1000 object medians 34.579 to 2.4127 ms and p95 35.6782 to 2.6587 ms. 28 release Studio tests passed. Initial lifecycle ran 1000 cycles, separate 5000 directory fixture hit NTFS per-file hard link limit. Replaced link setup with independent files and rerunning with process sampling. Next assess stress, Clippy, final native workflows and archive.

## STUDIO-004 / G / final regression and native workflows

All 15 gates passed including 704 all-feature tests, 548 each default and no-default, 417 headless, release subsets and builds. Pinned replay finished and audit verified 21 inputs. Native editor, component lab, browser and groups passed including stationary clicks, rejection, restart and 3840x2160. The release lifecycle and directory tests passed. Matrix completed 70 cases. Ten-minute soak completed independently of interrupted monitoring and lost 660 scheduler ticks during stalls. Remaining work is migration and limitations documentation, evidence cross-check and replacing the rolling archive. Preserve first/ unchanged.

## STUDIO-004 / H / supplemental native navigation

New large mode passed on the final binary with 5002 directory entries, Unicode parent, filename search, selection, persisted star and last folder, second-process recent Open and rejected dirty Open preserving the draft and zero history. Fixed verification assumptions about asynchronous readiness and modal coordinates. Extended audit passed including all 17 sealed hashes and 60 differential rows. Controls, scene docs and decision record updated. Next finish engineering, audit and migration notes and validate ZIP.

## STUDIO-004 / H / create-only Save As publication

Final review found native Save As used replacement publication even for new paths. Changed this route to check for an existing destination after the owned dialog, preserving create-only hard-link publication for new names. Release cd244b379f208cbb246399d188b07a117b3520734eaf4a069e35667bf32980f4 passed all 15 gates again plus browser, large and groups. Native button-only pictures omit shell history. Earlier pinned physics comparisons target the same engine code. Editor and lab repeats underway. Engineering and safety notes in docs/STUDIO_004.md. Next verify remaining workflows, migration notes and ZIP.

## STUDIO-004 / H / external review handover

The final editor and lab repeats passed. All five native workflows use release cd244b379f208cbb246399d188b07a117b3520734eaf4a069e35667bf32980f4. Final audit verified the original pins, replay digests, all 15 gates, all 17 sealed files and 60 group outcomes. Measured additional callback instrumentation at +59.6 us on the mean of two medians. Last ordinary control had a 105.2273 ms interval and discarded 12 ticks. Recovered all frames and marked missing process totals null. See docs/STUDIO_004_ACCEPTANCE.md for commands and owner tests, STUDIO_004.md for measurements, safety and failures, STUDIO_004_READINESS.md for limitations, audit and migration. Review bundle path is evidence/studio-004/gamorama-studio-004-review.zip. The builder replaces it only after checking every payload size, hash and CRC. Rebuild with python -B tools/archive_studio_004.py after checkpoint edits. No code work outstanding for this handover. Physical input and mixed DPI, independent audit, longer soak, GPU and memory attribution and optional previews remain open. No commit, merge or game changes.
