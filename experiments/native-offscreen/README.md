# Native offscreen validation

Run on Windows from the repository root. Use an uncovered desktop large
enough for the 1001 × 601 client. The exact pixel fixture uses 96 DPI.

```powershell
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-offscreen/validate.py target/release/gamorama5000-sandbox.exe target/offscreen-native
python -B experiments/native-offscreen/validate.py target/release/gamorama5000-sandbox.exe target/offscreen-timings --measure
python -B experiments/native-offscreen/summarize.py target/offscreen-timings/demo.log target/offscreen-timings
cargo test --locked --offline --release -p gamorama5000-engine --no-default-features --lib offscreen_retirement_observes_the_final_gpu_submission -- --ignored --nocapture
```

The native runner uses posted focus, keyboard and mouse events. It
captures the Windows-composited client, checks logical picks against the
same continuous destination in direct and fixed modes, verifies bar
classification and exercises the modal. Resize and minimize/restore
retain the compatible attachment. Recovery switches to Direct from
TooSmall and restores compatible Fit after an incompatible visibility
request. The rapid mode cycle records creation and retirement totals
and final-use ordinals. The separate native GPU test submits two uses of
the same target and checks a mapped marker from the final submission
after retirement is observed.

The pixel oracle checks each of sixteen texel-repetition positions, and
derives four bilinear samples by interpolating decoded fixture colors.
It also checks opaque and translucent patch colors against independent
linear-light calculations. Re-run the image checks using
`--verify-existing` with the capture directory. The matching-resolution
image shares the reference geometry and camera with Direct. The lower
resolutions intentionally produce different world edges and mask density.

## Observed comparison

Windows 10.0.26300, Intel Core i9-12900KF, NVIDIA RTX 5070 driver
610.74, Vulkan, Rust 1.100.1, locked offline release build with
`text,profiling`, FIFO presentation at 1000 × 600 physical and logical.
Each phase has 16 warm-up samples (265–270 ms) and 48 measured
presentations spanning 779–784 ms. Total collection is 640 presentations
across ten phases. Both scene sizes use the same camera, reference,
decoration, sprites and text in every rendering mode. The larger case
adds 3,200 shared-texture sprites. Existing geometry and batch counts are
the same across modes within each workload.

| Mode | World payload bytes | Small preparation µs | Small encoding µs | Shared-sprite preparation µs | Shared-sprite encoding µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Direct | 0 | 14.05 | 70.30 | 71.35 | 75.10 |
| 800 × 600 nearest | 1,920,000 | 14.00 | 84.75 | 69.60 | 88.70 |
| 400 × 300 nearest | 480,000 | 14.60 | 84.35 | 69.10 | 87.85 |
| 400 × 300 linear | 480,000 | 14.95 | 84.60 | 69.25 | 87.00 |
| 200 × 150 nearest | 120,000 | 14.45 | 84.30 | 71.10 | 89.85 |

Values are median CPU stage durations. The small and shared-sprite cases
submitted 699 and 19,899 world vertices respectively, with 300 overlay
vertices, five world batches and two overlay batches. Fixed mode added
one pass and one draw. Warm resource preparation reached 975.6 µs on
initial setup and 52.6–62.0 µs on measured later replacements. Sampler
changes reused the target. Steady-state glyph raster attempts and coverage
writes stayed at zero across all modes. Raw timings include total CPU
redraw, submission and warm-up data. These runs measure CPU wall time
and provide no GPU execution, allocation overhead or peak throughput
measurement.

Native evidence covers one DPI and the Vulkan sRGB route. Test messages
are synthetic. The screenshots capture compositor output.
