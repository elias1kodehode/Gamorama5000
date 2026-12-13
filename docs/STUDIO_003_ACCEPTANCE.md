# STUDIO-003 verification and handover

The delivered working tree extends the Elias commit `ec50f90822f3a8a8614a3d14cc1bd22d289d3786` on `feature/physics-materials-and-impulses`. No commit, new dependency, license change, unsafe Rust, engine or external-project edit. No build model or allowance is asserted from repository data. [Launch and controls](STUDIO.md) and [format](STUDIO_SCENES.md).

Evidence paths below start at `evidence/studio-003/`. The final working files are identified by `audit.json` and the review archive's `manifest.json`. STUDIO-001 and STUDIO-002 were already combined in the owner commit. H009's earlier checkpoint, review and excluded accounting root retain their historical meaning. Studio did not rerun or amend the accounting.

## Acceptance matrix

Verified denotes a demonstrated path, with boundaries listed where relevant. Partial indicates implementation or verification gaps. Native checks are Windows client captures driven by foreground test input. They are independent of physical owner acceptance.

| Sections | Result | Evidence and boundaries |
| --- | --- | --- |
| 1-4, scope and baseline | Verified locally | `baseline.txt`, `baseline.log`, 683 passed, 18 ignored. Existing retained controls, text and GCSS preserved. The requested session model and quota configuration are outside the project controls. |
| 5-7, state and ownership | Verified | `focused.log`, three runs at 600 ticks with 1,495 prepared solver points each. All transforms and velocities matched on restart. Foreign bodies and colliders rejected, selection and author handles restored. |
| 8-10, first playable | Verified and sealed | `first/` contains the early source, build, tests, command, executable hash, screenshots, event trace and injected script. Windows pause 755, Step 756, stop 0. Digest `0068e7a54c84db40` for the native sequence. The early digest hashed typed debug output before the file codec existed. Fixed Add and two rows were early limits. |
| 11-13, document and lifecycle | Verified | `scene.rs`, `focused.log`, `native/authored.scene`. All sample objects including boundaries are editable. ID allocation is scoped to one document activation. |
| 14-16, hierarchy and creation | Verified on primary paths | `native/group.png`, `add-menu.png`, `placement.png` in the same directory. Keyed, searchable eight-row pages in a shared retained inspector. Shift-click tested. Full-containment marquee tested in Rust. Flat lists only. |
| 17-19, tools and group edits | Verified on primary paths | Three gesture commits in `native/events.log`. Group rejection, ID preservation, pivot rotation and negative fractional snapping in `focused.log`. One invalid member blocks the whole group. Group resize omitted. Hardware modifier and capture combinations remain owner checks. |
| 20-22, camera and workspace | Partial | Frame and fit, splitter and resize tests, `native/frame.png`, `resized.png`, malformed preference test. OS chooses position. Mixed monitors, monitor removal and extreme UI scale combinations remain unverified. |
| 23-25, physics inspection | Verified on primary paths | `native/object.png`, `world.png`, `debug.png`, actual mass, initial motion, radius, gravity and frequency assertions. Real runtime pick, contact and transient impulse. No sleep data. Hardware performance across every worker and setting combination is untested. |
| 26-29, codec and publication | Verified on local volume | Round trip `010a9e49a0c9e403` and equal simulation for 600 ticks. Bad version, syntax, ID, kind, shape, size, non-finite and settings tests. Missing parent rejected. Existing file protected. No real disk exhaustion, process kill during publication, network volume or power interruption testing. |
| 30-31, dirty state and lifecycle | Verified | Save before pending New failed without replacing the scene. Repeated close kept the draft. Cancel, Discard, overwrite cancellation, Save on close and new clean history demonstrated. `native/failed-save.png`, `unsaved.png`, `overwrite.png`. |
| 32-33, history and prediction | Verified | History and stale worker tests in `focused.log`. Group and property changes restore authoring only. Path selection follows a dynamic primary or the first dynamic ID. |
| 34-35, diagnostics | Partial | Centers and velocity toggled natively. Contact and impulse, CCD witnesses, outlines and optional dynamic island links use public observations. No native capture for every transient mark, island stage or rejection combination. Query bounds are used for framing and marquee. There is no separate spatial-index overlay. |
| 36, laboratories | Verified | Five files in `sandbox/assets/studio`, each loaded and stepped 180 times. The passage recorded two transitions and the rotor four. |
| 37, interaction | Verified on primary paths | Ordered action trace, retained field edits, checked shortcuts, operation messages and GCSS reload. Physical IME, clipboard, touchpad and accessibility behavior remain owner checks. |
| 38, release observations | Partial | `workloads.log`, `native/events.log`, `performance.csv`. CPU, callback intervals and draw recording measured. No GPU/compositor timing or allocator high-water measurements. |
| 39-40, automated coverage | Verified | 25 passing focused tests plus one separately executed ignored release workload. Includes two Step actions within one callback and 0, 1, 4 and 5 scheduled ticks. |
| 41, native release | Verified with injected events | `native/observations.json`, `events.log`, two ordinary scene files and genuine screenshots. No owner-input claim. |
| 42, compatibility | Verified locally | 15 gates and pinned replay comparisons, `audit.json`. Native lab tabs, selection, large scroll and resize in `native/components/`. Legacy UI through workspace tests. |
| 43-46, continuity, scope and handover | Recorded | CHECKPOINT, REVIEW, decisions, guides, scripts and one verified ZIP. No unrelated engine or framework replacement. |
| 47, end-to-end | Core workflow verified | Owner smoke test and partial items above remain open. |

## What the native runs show

The release program moved two selected ramps together, undid and redid the edit, rotated and resized one, then placed and named a snapped circle. The file digest `37efee530f65c435` survived simulation, a transient impulse, pause at tick 239, step to 240, restart, stop and reopen. History stayed at five until New. A second run inside the same window started empty. It created a static platform and falling circle, changed the mass to 2.5 kg, enabled detailed contacts and survived a failed save before New. After saving, running to tick 284 and inspecting the platform in contact, Stop returned to the authored start. Reopening reproduced `64112ea8e83404ea`. A final close saved a pending rename to a disposable copy. The archived `from-empty.scene` preserves the pre-rename fixture.

The suite uses owned release windows and disposable GCSS, preference and file paths. The first component-lab invocation resolved a same-named Python module from the benchmark directory. The verifier now selects the native script by path. The component stage was rerun separately with `--components-only` against the identical executable. The earlier gate pass was superseded by the final pass after changes to draft publication, diagnostics and stepping.

## Compatibility

- Format, workspace all-target check, strict Clippy for all and no default features, debug and release all-target builds all passed.
- Workspace totals including doctests were 696 all features, 546 default and 546 no default features. Headless engine passed 415. There were 19 ignored in the all-feature run, including the new release observation run separately.
- Release subsets passed 48 integration, 29 CCD, 5 island, 17 input and 4 native application tests. These counts overlap workspace coverage.
- Pinned byte comparisons passed 384 translation, 768 rotation, 768 sensor, 768 angular sensor, 120 prediction and 600 observation rows plus 6,000 material and impulse replay ticks. The 41 rotation safety rejections and 39 angular sensor coverage gaps remain. No expectations were changed.
- Scalability compared 546 records each for legacy and causal modes excluding step duration. Rotor comparisons checked commit, digest, outcome, impacts, angular samples, batches and CCD work over 64 records each for solver and both. See `replay/summary.json` and `audit.json`.

## Release observations

Each table cell gives the median and nearest-rank 95th percentile in milliseconds. One warm-up and 25 samples per count for Rust operations. Native canvas and callback samples use all traced frames of the given count and overlay combination. These are spaced dynamic boxes with zero gravity and one collider each. The tests avoid contact-heavy simulation. Use the pile and stacks to inspect contacts separately.

| Stage | 10 objects | 100 objects | 1,000 objects |
| --- | ---: | ---: | ---: |
| Validate and build | 0.004 / 0.007 | 0.018 / 0.028 | 0.189 / 0.255 |
| Save with file sync | 1.110 / 1.338 | 1.230 / 1.601 | 2.157 / 2.390 |
| Load and publish | 0.367 / 0.579 | 0.518 / 0.647 | 5.799 / 7.964 |
| Play | 0.003 / 0.003 | 0.014 / 0.021 | 0.191 / 0.226 |
| First simulation tick | 0.010 / 0.013 | 0.035 / 0.043 | 0.300 / 0.361 |
| Group translate and commit | 0.021 / 0.023 | 0.329 / 0.357 | 34.898 / 37.080 |
| Hierarchy and layout | 0.028 / 0.033 | 0.033 / 0.039 | 0.075 / 0.109 |
| Background wait for 600 ticks | 0.254 / 0.316 | 1.667 / 1.738 | 16.557 / 18.381 |
| Canvas without overlays | 0.008 / 0.009 | 0.027 / 0.029 | 0.152 / 0.165 |
| Canvas with centers and velocity | 0.010 / 0.012 | 0.052 / 0.057 | 0.402 / 0.440 |

The 1,000-object full-group commit exceeded two typical callback intervals. This is a follow-up for STUDIO-004. The probe checks a large proposed set and reconstruction follows a successful probe. The table alone cannot attribute costs to each operation. At that size the median Stop was 0.091 ms, runtime pick 0.009 ms, marquee 0.147 ms, document clone 0.037 ms and prediction submission 0.038 ms. Submission and worker wait are measured separately. The ordinary editor polls without waiting. Canvas time measures CPU command recording only. Median callback intervals with the two overlays were about 16.6 ms. This does not measure compositor presentation or scanout. Canonical file sizes were 776, 7,077 and 73,240 bytes. File size and clone time are proxies for history cost. They do not measure heap allocations.

## Reproduce from the project root

```powershell
cargo run --locked --offline --release -p gamorama5000-sandbox --features text -- --studio
New-Item -ItemType Directory -Force evidence/studio-003 | Out-Null
cargo test --locked --offline -p gamorama5000-sandbox --features text studio -- --nocapture
cargo test --locked --offline --release -p gamorama5000-sandbox --features text studio_release_workloads -- --ignored --nocapture *> evidence/studio-003/workloads.log
cargo build --locked --offline --release -p gamorama5000-sandbox --features text
python -B sandbox/tools/verify_studio_003.py
python -B benchmark/measure_studio_003.py
python -B benchmark/verify_studio_003.py gates
python -B benchmark/verify_studio_003.py replay
python -B benchmark/verify_studio_003.py audit
python -B tools/archive_studio_003.py
```

The benchmark generates the disposable grid files needed by the Windows verifier. Use an interactive desktop and leave the test window unobscured. The established replay script requires the original pinned examples under `target/native-input-lifecycle/baseline` and freshly built candidate examples under `target/physics-rotational-ccd/candidate-build/release/examples`. The ZIP intentionally excludes executables. The audit compares the recorded release binary on this machine. The archive is a review bundle for the baseline checkout.

## Owner smoke test

1. Launch maximized. Place a circle, static platform and kinematic rotor. Change mass, angular velocity, material and sensor properties. Check field shortcuts, Unicode names and draft cancellation.
2. Try marquee and hierarchy selection, duplicates and deletion. Rotate around the primary and translate on X. Test blocked movement and Undo. Pan, frame and snap across negative coordinates.
3. Save As, try Cancel on overwrite, then load. Try a malformed copy with a dirty draft. Confirm the current scene survives. Close twice, cancel, then save on close.
4. Play, pause, select a moving body and Step twice. Apply the temporary impulse. Stop and verify the authored pose and history. Try the contact overlays on stacks and the sensor gate in the rotor example.
5. Resize, change UI scale, switch monitors, restore after disconnect, reload valid and invalid GCSS and compare the component laboratory. Use a fixture clipboard only.

Suggested commit message is `Generalize Studio scene authoring, isolated simulation and versioned persistence`. No commit has been created.
