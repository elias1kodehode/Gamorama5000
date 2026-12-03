# Native text validation

Run on Windows from the repository root. The capture script brings only the
demo window to the foreground capture layer and closes it after the sequence.
Use an uncovered desktop at 96 DPI for the pixel fixture.

```powershell
cargo build --release --locked --offline -p gamorama5000-sandbox --features text,profiling
New-Item -ItemType Directory target/text-masks
$env:GAMORAMA_MASK_EVIDENCE = (Resolve-Path target/text-masks).Path
cargo test --locked --offline -p gamorama5000-engine --features text --lib real_masks_match_prior_probe_and_guards_are_zero_on_reuse
python -B experiments/native-text/validate.py target/release/gamorama5000-sandbox.exe target/text-captures --mask target/text-masks/glyph-36-18.pgm
python -B experiments/native-text/validate.py target/release/gamorama5000-sandbox.exe target/text-timings --measure
python -B experiments/native-text/summarize.py target/text-timings/demo.log target/text-timings
```

Use fresh capture and timing output paths. The exact coverage test compares
paired padded A glyphs on black with the production CPU mask for neutral,
gold and half-alpha red tints. The script checks zero coverage exactly and
uses a six-code-value RGB tolerance for positive coverage. It verifies
overlay invariance, changed counters, label motion with the camera,
world clipping, compositing over the blue sprite and window resize.
Use `--verify-existing` with the same capture and mask paths to rerun
verification without launching a window. PNGs describe the desktop
composited output.

The measurement uses 692 presented samples from the optimized native demo
at 1100 × 680 logical and physical pixels on the test desktop. Cold starts
with an empty atlas. Control and DenseControl submit the same primitives
and sprite as their matched text workloads. Dense submits 384 additional
retained labels. Changing shapes two new values per update. Buckets cycles
four zoom settings. Exhausted submits several hundred diverse glyphs at
large sizes as the four pages fill. The five matched steady-state
workloads discard their first 15 samples, about 250 ms each.
The capture log records per-redraw CPU durations and counters. Raster,
upload and text geometry times are included in preparation. Encoding,
layout construction and preparation are distinct intervals. Queue writes
and CPU scope timings describe CPU work and API payload. GPU execution and
peak throughput require separate measurement.

## 011D.2B Windows results

Intel Core i9-12900KF, NVIDIA RTX 5070, Vulkan, Windows 10.0.26300, Rust
1.100.1 and FIFO presentation. Median preparation was 3.3 µs for the
matched control, 18.9 µs for the resident HUD, and 18.4 µs for the changing
HUD. Changing layout creation took 54.2 µs separately. The repeated
4,736-glyph frame took 421.3 µs to prepare versus 3.9 µs for its control.
The first cold redraw took 535.7 µs and rasterized the maximum 64 glyphs.
The first two redraws uploaded 29,702 bytes combined.

Zoom cycling admitted 98 new masks with 138,869 bytes of dirty payload
over 100 samples. The exhaustion phase reached four pages, 842 entries
and 837,347 occupied padded texels. The final sample reused 818 cached
outcomes, including 539 permanent rejections, and incurred zero raster
attempts or dirty writes. These numbers describe one timed native run.
The raw samples and exact measurement spans are in the handover.
