
# Native UI validation

The sandbox uses the existing text feature for the demo and profiling for
renderer diagnostics. Build and run from the repository root on Windows.

```powershell
cargo build --release --locked --offline -p gamorama5000-sandbox --features text,profiling
python -B experiments/native-ui/validate.py target/release/gamorama5000-sandbox.exe target/ui-validation
cargo test --release --locked --offline -p gamorama5000-engine --features text --lib ui::tests::performance -- --ignored --nocapture
```

The runner needs a fresh output directory and an uncovered desktop large
enough for the 1220 × 650 initial client and 1080 × 620 resized client. It
uses posted Win32 motion and button transitions, checks the engine's
routed event log, and captures the composited client. When Windows
withholds foreground activation it posts native window activation and
focus notifications to the demo. This mode and the observed DPI are in
the result. The runner restores the original desktop pointer. It is a
synthetic input test.

The interaction timing uses production resolution with either five or
128 registered regions and two transitions per update. The first 2,000
updates warm the two queues. The following 20,000 samples time validation,
layout stability comparison, routing, activation and hover. Registration,
event construction, layout, drawing and presentation occur outside the
timed span. Renderer diagnostics in the native run independently check
resident text.
