# Presentation laboratory verification

Run from the repository root on an interactive Windows desktop. These
scripts reuse the existing first-party native capture and pixel readers.
Use fresh output directories for reruns. Builds share the repository
target directory. Disabling incremental output and dev/test symbols
keeps the cold validation footprint bounded.

```powershell
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-presentation-lab/validate.py target/release/gamorama5000-sandbox.exe evidence/011g/native-complete
python -B experiments/native-presentation-lab/measure.py target/release/gamorama5000-sandbox.exe evidence/011g/performance
python -B experiments/native-presentation-lab/checks.py
```

The first script positions only the laboratory window, sends scripted
keyboard and pointer messages and records the resulting native events,
snapshots and client pixels. Focus testing uses the existing separate
focus witness. The log separates native output from deliberately injected
events. Validation-only **F7** requests incompatible visibility in an
active fixed view, **F9** attempts unsupported linear/integer settings,
and **F8** applies a force designed to trigger the physics velocity guard.
The ordinary laboratory does not process those validation controls.

Measurement uses eight seven-second release runs, with the first 1.5 s
discarded as warm-up. Each process starts with its declared body count,
rendering mode, pose sampling and requested redraw rate. The raw `update`
and `render` schemas are in `measure.py`. Timing intervals are CPU-side.
`--verify-existing` recomputes results from the retained raw logs.
All raw `lab`, `draw` and `pointer` fields are defined in `validate.py`
and the sandbox's opt-in validation module. The native run uses queued
in-client test events for pointer and keyboard interaction, and an
independent real desktop focus witness. Both runners leave originals in
their output directories. `seal.py` verifies the resolved scope and makes
the single review ZIP on the original checkout.

[Application and control reference](../../docs/PRESENTATION_LAB.md)
