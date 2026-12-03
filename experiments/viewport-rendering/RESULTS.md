# 011A experimental results and reproduction

## Recovery and coverage

| Area | Recovered state | Completion |
| --- | --- | --- |
| A and D, mapping and input | Standalone Rust source, tests, matrix replay and CPU measurements complete before interruption | Reused recorded checks. Native probe projects a synthetic cursor marker and can consume live motion. Real click selection and metrics-generation routing belong to 011C. |
| E, scheduler and interpolation | Exact-scheduler probe, byte-replayed samples, integration notes and focused runtime tests complete | Reused results. A high-refresh production redraw callback was outside the probe. |
| B, C and F, native presentation | Isolated renderer patch, WGSL and scene source existed. A prior release-build log finished, but the recovered executable did not run the viewport probe. | Recreated the isolated source using Git archive, checked the resulting executable by its reported mode and captured working direct, fixed, size-matched and hybrid passes. Retained the prior build log and wrong-binary run. |
| Source analysis and decisions | Current path trace, external reference inventory, preliminary proposal and six production benchmark runs existed | Completed roadmap, validated archive, summarized timing and explicit limits. |

## A and D · Mapping and picking

The model includes the exact production transform module and calls `Camera2d` for forward and inverse camera transforms. It exercises fit, fill, stretch, fixed height, fixed width, camera extent and logical-window compatibility. The projection and inverse use the same content rectangle and independent target dimensions. Its interior comparisons preserve fractional coordinates. The strict integer preset rejects incompatible policy/resolution combinations and windows smaller than the target. Downgrading to fractional fit or cropping is a separate proposed choice.

- 12 tests passed. A deterministic 7,840-case matrix replayed byte for byte. There were 5,720 valid mappings and 2,120 expected rejections (1,300 incompatible integer fit, 160 below target, 100 target limits and 560 dimensions). No unexpected failures or ignored cases.
- 91,520 interior samples plus boundary tests exercised the three round trips. Observed maxima were 3.638 × 10⁻¹² world units, 9.095 × 10⁻¹³ physical pixels and zero in the logical round trip for the sampled inputs. The test bound was 10⁻⁷. This is numerical model precision, separate from GPU quantization and platform pointer resolution.
- Optimized CPU probe on the i9-12900KF measured 153 batches per stage across three repetitions. Preparation mean/median/p95 were 17.23/16.44/22.56 ns per operation. Pointer-to-world was 16.72/16.28/18.99 ns. These batches exclude OS events, rendering and app allocations. Results characterize a single mathematical map and are unsuitable as absolute frame costs.
- Format, strict normal/test Clippy and test/release compilation passed. The manifest stores commands, hashes and counts. [Mapping evidence](../../evidence/011a/mapping/run-01/manifest.json)

```powershell
python -B experiments/viewport-rendering/mapping/run.py target/011a-mapping-reproduction
```

## E · Fixed-step read-only presentation

Seven isolated Rust tests and 1,048 repeatable frame records cover 30/60/90/120/144 Hz and irregular draws, using the actual scheduler at 60 ticks/s. All cadences committed 120 ticks over two seconds and kept the authoritative final X at 240. Interpolated final X was 238 in the linear fixture, a one-tick delay. The 144 Hz case reused endpoints on 168 of 288 zero-tick frames. Irregular admission also had 20 frames with multiple ticks. A reversal fixture exposed extrapolation error. The presentation model tested discontinuities, bounded catch-up and failed steps without changing authoritative state. Ten focused production runtime tests passed separately. There is no solver/GPU synchronization measurement. [Method, ownership and reproduction](interpolation/README.md)

## B, C and F · Native observations

The authorized experimental copy links the locked, offline production dependencies. It reuses the application event loop, Draw2d, camera, vertex generation, sprite texture registry, adjacent batching, surface recovery and CPU profiling. The copy changes the view to a reference 800 × 600, adds an integer physical rectangle with viewport/scissor, and adds one independent surface overlay. In offscreen modes it first draws the world to an intermediate texture and composites into the surface with one additional draw. The scene uses a grid, blue circle, white ring and axis marker, gold triangle/frame, a shared blue/gold checker sprite, and a small gold cursor ring. It includes a synthetic cursor sample in the capture mode so captures can be reproduced. Clipping and input mapping approximate the fit rectangle independently in this feasibility probe. Production must share the exact prepared rectangle to avoid discrepancies around rounded edges.

- Windows 11 x86-64, Rust/Cargo 1.100.1, i9-12900KF, RTX 5070, Vulkan, NVIDIA 610.74, Windows driver 32.0.16.1074, Bgra8UnormSrgb, Fifo. Device reported max 2D dimension 32,768. This is an adapter observation, far above the proposed memory budget in most aspect ratios.
- The surface measured 960 × 640, then 601 × 801 after resize, then 961 × 641 on the second display with a moved/rotated/zoomed camera. Winit reported 2560 × 1440 at 144,000 mHz and 1920 × 1080 at 60,000 mHz, both scale 1. Windows reported the primary mode as 143 Hz through WMI. The sources use different precision for reporting refresh.
- Five capture modes completed 76 application-side presentations each. Fit showed bars at portrait aspect. Stretch occupied the full rectangle and distorted the circle. The [nearest portrait](../../evidence/011a/native/captures/nearest-40.png) retained sharp texel changes and the [linear portrait](../../evidence/011a/native/captures/linear-40.png) blended them. The crisp stripe HUD stayed at the same physical pixels. The checks independently validated 19,440 HUD samples and 15 portrait/landscape bar observations in sRGB surface readbacks. The copied pixels precede compositor display. Camera and pointer evidence uses the declared synthetic sample. Real click routing, subviewport occlusion, mixed-DPI monitor movement and fullscreen/minimize transition coverage are deferred to 011C.
- Fixed target created once at 160 × 120 (76,800 bytes) through all three surface sizes. Matched mode changed from 853 × 640 to 601 × 451 to 855 × 641, producing three target allocations of about 2.18, 1.08 and 2.19 MB payload. CPU creation and validation of this matched sample took 0.072, 0.032 and 0.035 ms. Direct created no target. Driver allocation and retirement were not measured. The probe bounded each single target to 64 MiB and replaced it after successful creation. The proposed aggregate cap accounts for overlap and in-flight retirements more conservatively.
- Captioned captures are available by filename, with no injected UI font. The fixed target's nearest mode used fractional magnification in these capture sizes. Exact integer scaling is exercised by the mapping tests. Native strict pixel snapping and integer-transition quality need follow-up with the optional target implementation. Transparent compositing, MSAA, HDR, device-loss storms, dynamic-resolution feedback and artificial allocation failure remain unverified.

## Timing boundaries

Six existing-engine runs used the production shared texture workload at 1280 × 720 with seed 12345, 1 second of warm-up and 3 seconds of measurement. Every run met configuration checks and had 180 presentations and one draw and bind per frame. At 100 and 10,000 sprites, uploads were 19,200 and 1,920,000 bytes/frame. Geometry means ranged 0.004–0.006 and 0.221–0.267 ms. CPU redraw means ranged 0.334–0.345 and 0.850–0.976 ms. The source hash matches the protected baseline. The metadata's dirty flag reflects the untracked 011A research. It does not indicate production source differences. Historical shared-texture timings are documented separately. [006E benchmark baselines](../../docs/BENCHMARKING.md)

The isolated comparative probe used the same scene across its modes, with 100 or 10,000 extra shared-texture sprites in addition to the checker sprite and shapes. Each mode and load ran three times with rotated mode order, 12 successful warm-up presentations (~0.2 s) and 60 measured presentations (~1 s). Every run reported one matching 960 × 640 surface configuration and zero skipped/failed acquisition samples. Ready-state geometry, upload, encode, submit, acquire, present and total CPU wall time are included in the raw export. The timed runs exclude surface readback and monitor moves, and do not compare directly with the different 1280 × 720 production scene. The copy's built-in draw counter covers existing batches only. Add one native HUD draw to every mode and one composite draw in offscreen modes.

| Extra sprites | Mode | Total CPU mean ms, across run means | Range of run means (ms) | Highest run p95 (ms) | Encode mean (ms) |
| ---: | --- | ---: | ---: | ---: | ---: |
| 100 | Direct | 0.210 | 0.204–0.213 | 0.324 | 0.045 |
| 100 | Matched target | 0.236 | 0.214–0.259 | 0.378 | 0.059 |
| 100 | Fixed nearest | 0.239 | 0.225–0.265 | 0.382 | 0.060 |
| 100 | Fixed linear | 0.231 | 0.221–0.244 | 0.336 | 0.059 |
| 10,000 | Direct | 0.806 | 0.778–0.831 | 0.942 | 0.060 |
| 10,000 | Matched target | 0.790 | 0.767–0.811 | 0.953 | 0.062 |
| 10,000 | Fixed nearest | 0.775 | 0.754–0.791 | 1.018 | 0.063 |
| 10,000 | Fixed linear | 0.803 | 0.776–0.822 | 1.021 | 0.068 |

At small load the extra pass coincided with about 14–15 μs more CPU encoding. At 10,000 sprites, geometry generation (0.205–0.231 ms mean by run) and upload dominate that difference. Total redraw results overlap between modes at large load. Fifo and a paced event loop constrain throughput. Acquisition and present calls can wait; the CSV reports them separately. No device timestamp queries were enabled, so GPU execution, displayed latency, and GPU bandwidth savings remain unknown. The architectural choice preserves direct rendering to avoid unconditional attachment and pass costs. There is no evidence for preferring a compositor mode solely by these timings.

## Reproduce the native probe

From the repository root on Windows, with the locked Cargo cache available. Use fresh evidence paths to preserve these results. `prepare.py` uses a Git archive of the production baseline, modifies only its copied renderer, and substitutes the isolated probe as the copied benchmark executable. Preserve the explicit manifest and target directories when building, since the regular benchmark executable has the same filename.

```powershell
python -B experiments/viewport-rendering/native/prepare.py
cargo build --offline --locked --release -p gamorama5000-benchmark --manifest-path target/011a-native-src/Cargo.toml --target-dir target/011a-native-build
cargo clippy --offline --locked --release -p gamorama5000-benchmark --manifest-path target/011a-native-src/Cargo.toml --target-dir target/011a-native-build -- -D warnings
python -B experiments/viewport-rendering/native/run.py target/011a-captures-reproduction --kind capture
python -B experiments/viewport-rendering/native/pixels.py target/011a-captures-reproduction
python -B experiments/viewport-rendering/native/run.py target/011a-timing-reproduction --kind measure
```

Capture verification records the exact two-display fixture and sizes available here. On another display setup, inspect the logs and actual dimensions before comparing pixels. A post-measurement Clippy correction replaced a fixed-width pixel-readback iterator with `as_chunks::<4>()`. The earlier source and manifest are preserved for exact measured provenance. This code executes only during captures. The release build and strict lint were checked after the change.
