# Native viewport verification

From the repository root on Windows, build the production sandbox and benchmark using the locked dependency cache. Run graphical checks on an uncovered desktop with the claimed monitor layout. Use fresh output directories to preserve earlier results.

```powershell
cargo build --locked --offline --release -p gamorama5000-sandbox -p gamorama5000-benchmark
python -B experiments/native-viewport/capture.py target/011c1-capture-reproduction
python -B experiments/native-viewport/verify.py target/011c1-capture-reproduction
python -B experiments/native-viewport/bench.py target/011c1-timing-reproduction
```

The capture runner positions only its own demo window as topmost. It sets the client size, maximizes/restores, minimizes/restores and moves the window to the recorded second-monitor coordinates. It reads the client portion of the Windows desktop into PNGs. It uses the demo's validation sequence at 1281 × 720 to select fit, fixed height, a translated/rotated/zoomed camera, then legacy logical. This makes camera changes repeatable without scripted keyboard input. The pixel checks cover scissor edges at odd dimensions, the gold line crossing the world boundary, circle proportions, the overlay across policies and camera changes, texture colors and translucent ordering.

The scripted capture expected active monitors at desktop positions (0,0) and (2560,349), both at 96 DPI. Adjust the final move coordinates on a different setup. A real mixed-DPI transition is still an owner smoke check where available. The pure tests change scale from 1.25 to 1.5 and verify invalidation and coherent viewport preparation. Failed acquisition and stale publication are exercised as state transitions, without forcing a native device loss. See the console log for the actual client extent sampled at each presentation.

The benchmark alternates legacy and configured world-only passes at 1280 × 720, 100 and 10,000 sprites, seed 12345, 1-second warm-up and 3-second measurement. Both modes use the same immutable shared texture and deterministic positions. It verifies one draw, one bind, six vertices and 192 vertex bytes per sprite per presentation. The per-run raw files include all stage means and percentiles. Those represent CPU durations at a paced 60 Hz, Fifo presentation. Native GPU execution and scanout latency were not timed. Configured overlay work is covered by the separate native demonstration. The first measured comparison exposed extra work in the configured identity sprite route. The final source projects the two opposite corners of identity-transformed sprite quads and expands those to four, as legacy does. The original timing series remains in the evidence archive.

The earliest screenshot attempt captured other desktop windows occluding the demo. Its invalid PNGs were moved to disposable target storage and excluded from review. The second attempt failed to acquire keyboard focus. The successful run used topmost placement of the demo and a renderer-independent scripted sequence. The logs for both attempts are retained. [Native presentation](../../docs/NATIVE_VIEWPORT_PRESENTATION.md)

## Half-pixel resize regression

Run the focused production test and capture after building the corrected release sandbox. The capture needs space for a 1312 × 1201 client on the primary display.

```powershell
cargo test --locked --offline -p gamorama5000-engine --lib presentation::tests -- --nocapture
python -B experiments/native-viewport/capture.py target/011c1-half-pixel --half-pixel
python -B experiments/native-viewport/verify.py target/011c1-half-pixel --half-pixel
```

The test sweeps integer client widths 300–2000 and heights 300–1200 with a fixed 800 × 600 reference. It rotates through scale factors 1, 1.25, 1.5 and 2. An independent integer oracle derives coverage from the 4:3 ratio. The native check verifies the snapshot, the first and last covered rows, the adjacent bar pixels, and the overlay at 656 × 603, 328 × 301 and 1312 × 1201. The archived timing series predates the correction and keeps its original source and binary hashes. The fix only changes how the rectangle is prepared. Camera projection, the draw streams and the measured full-client 1280 × 720 rectangle stay the same.
