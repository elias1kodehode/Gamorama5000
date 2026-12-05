# Native world panel reproduction

Run from the repository root on an interactive Windows desktop. Both
native runners use the existing sandbox binary and shared `target/`
tree. Use fresh evidence output directories for new recordings.

```powershell
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-world-panels/validate_panels.py target/release/gamorama5000-sandbox.exe evidence/011g1/native-final
python -B experiments/native-world-panels/measure_panels.py target/release/gamorama5000-sandbox.exe evidence/011g1/performance-final
python -B experiments/native-world-panels/check_panels.py
python -B experiments/native-world-panels/seal_panels.py
```

The first runner uses the established Win32 message sequence for controlled
input. It also uses a separate focus witness to record actual OS focus loss
and restoration. Its paused fixture makes captures comparable. The `lab`
and `draw` streams retain the 011G schemas. `panel` adds the update ID,
selected panel mode, last successful frame identity and metrics generation,
actual client dimensions and scale, published panel, and active, retired,
peak, allocation and reuse counts. A zero presentation ID/generation in
this record denotes an absent current snapshot. `panel_pointer` records
the event's frame, metrics generation and picking outcome. The verifier
uses separate geometry and a 1:1 fixed capture to check the target sampling.

Performance starts four seven-second release runs with the same actor count,
camera, sampling, native overlay and 120 Hz request, alternating the panel
mode between the Direct and Fixed pairs. The first 1.5 s of each run is
excluded. The application reports CPU phases and successful present calls.
Full-client and separate-panel runs rasterize different surface areas.
The independent ignored CPU test compares default and explicit full-client
rectangles using identical geometry, ten rotated pairs per raster mode and
100,000 timed preparation calls per sample. Keep other captures/builds idle
during measurements. Both scripts accept `--verify-existing`.

[Control reference](../../docs/PRESENTATION_LAB.md) ·
[Public contract](../../docs/NATIVE_VIEWPORT_PRESENTATION.md#application-defined-world-panel)
