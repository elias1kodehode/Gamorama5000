# 011F.4 reproduction

Run from the repository root on Windows x64 with the approved Rust
toolchain and offline cache under `target/011d2a2/cargo-home`. The
baseline is commit `c67863f2a06a8c7f1d1ad4e1ea20cd2a53928eca`.
The scripts check out disposable exports below `target/011f4/` and
copy the live production solver files into the production export.
Use a fresh `--tag` for every repeated campaign. Evidence from the
reviewed run is in `evidence/011f4/`.

```powershell
python -B investigations/011f4/run.py replays --tag final
python -B investigations/011f4/validate.py
python -B investigations/011f4/run.py performance --tag final --rounds 8
python -B investigations/011f4/run.py matching --tag final --rounds 6
python -B investigations/011f4/analyze.py
```

The replay harness builds on the original fixture and digest code in
`investigations/011f3/`. It compares 50 principal cases, eight initial
perturbations and an additional 1,800-second stress case against the
sealed A and B records. It also compares 11 new scenes with the same
initial conditions in both solvers. `workloads.rs` states the selected
dimensions, inertia inputs, gravity, spin and schedules. For the two
force pulses, `pulse` records give the authoritative pose and velocity
around tick 10, along with the last suppressed closing speed, gravity
contribution and original target. `measured` records give prepared
point count, maximum depth, squared depth sum and suppression count.
`body` records retain the original schema with five seconds of tail
motion and energy. The original finite-floor failure controls retain
escaped bodies. The native and lifecycle tests remove them as usual.

The performance build adds only a test driver for the existing
`step_profiled` entry point. It uses the approved four workloads at 60 Hz,
100 warm-up ticks and 360 timed ticks per workload per process, with eight
rounds. Alternate solver order per round and rotate workload order. Run
with both demo windows closed, and allow unrelated builds to finish
first. `layout.json` records x64 sizes. `analysis/performance-rounds.csv`
contains the median and nearest-rank p95 in nanoseconds. The separate
replay build counts depths and suppressions outside the performance run.
The `matching` campaign also measures an isolated control with the
original matching loop and the production entry flag and refresh path.
It runs the same zero-restitution workloads and records entry member
offsets. `performance-release` precedes the inline hint on `match_row`.
The same production source with that single attribute omitted reproduces
the first campaign.

## Native validation

Build the normal production sandbox and run the existing lifecycle
validator on the interactive desktop. Use a fresh output directory.

```powershell
$env:CARGO_HOME = (Resolve-Path target/011d2a2/cargo-home).Path
$env:CARGO_TARGET_DIR = (Resolve-Path target/011d2a2/build).Path
cargo build --locked --offline --release -p gamorama5000-sandbox --features text,profiling
Copy-Item target/011d2a2/build/release/gamorama5000-sandbox.exe target/011f4/interpolation-final.exe
python -B investigations/011f4/native.py evidence/011f4/native-build-final-details --build --tag final
python -B investigations/011f4/native.py evidence/011f4/native-065-final --tag final
python -B experiments/native-interpolation/validate_lifecycle.py target/011f4/interpolation-final.exe evidence/011f4/native-lifecycle-final
```

The second run adds rectangle pose and velocity logging to the normal
0.65 validation demo in a disposable export. The demo's standard
validation mode admits half the delivered elapsed time. The solver
remains at 30 Hz. The harness switches between Latest and Interpolated
and checks Direct and Fixed rendering. Its screenshots show the game
window, and the `boxstate` rows come from the authoritative world.
Each verify script supports `--verify-existing` for the native logs.

The single review ZIP includes the complete report, exact production
patch, retained diagnostic source, observations and check logs. Raw
evidence and original files remain in their repository directories.
Run `python -B investigations/011f4/seal.py` on the review checkout
after the runs complete to verify their scope and package them.
