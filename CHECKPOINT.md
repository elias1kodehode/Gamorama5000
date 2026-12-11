# Physics material policies and impulse API checkpoint

- Branch `feature/physics-materials-and-impulses`. Baseline
  `56d23cb8732c2d17864967dc9050e0e9329aa175`.
- Phase A complete. Locked baseline source is reproducible from Git and the
  pre-edit workspace test run passed (542 tests including doctests, 15
  ignored). Evidence is under `evidence/physics-materials-impulses/`.
- Contact preparation uses maximum restitution and geometric-mean friction.
  Support classification is part of warm starting. The engine has no sleeping
  state or wake path.
- Selected a typed world-level restitution setting and retained geometric-mean
  friction. Keep public descriptor layouts and the version 1 scene codec.
  Use existing motion revision and tick input semantics for impulses.
- Phases B and C implemented. The new setting invalidates only warm-start
  history on changes. The immediate impulse APIs share velocity validation
  and motion revisions and are available through the runtime tick inputs.
- Seven initial analytical tests passed, including the 16-case peg matrix.
  Added separate warm-support and runtime cases for the next verification run.
- Native Windows release capture passed on RTX 5070/Vulkan using the
  interactive desktop. Eight screenshots and a native numerical smoke
  report are under `evidence/physics-materials-impulses/native/`. An earlier
  sandboxed attempt could render but did not receive keyboard input.
- Full workspace debug/release builds, tests, check and strict Clippy
  passed. The final source passed format, all-feature tests, strict
  Clippy with and without optional features, nine release physics
  regressions and the text-feature native smoke.
- Both benchmarks completed with dedicated Cargo outputs. All 3,000
  default-policy tick digests matched the pre-edit revision. Two
  600-tick impulse comparisons and repeated alternative-policy replays
  also matched. Dense mean step was 1,076.59 µs baseline and 1,088.18
  µs candidate. Mean contact preparation was 42.19 versus 41.99 µs.
  A 512-impulse center batch averaged 10.46 versus 2.59 µs.
- The comparative runner now checks that the candidate accepts a new
  rule before collecting data. This caught an initial shared-target
  executable mix-up before the final measurement.
- Implementation and validation complete. The review ZIP and checksum
  record are under `evidence/physics-materials-impulses/`. The archived
  verification records cover code, analysis, replay, timing and native
  captures. [Verification results](docs/PHYSICS_MATERIALS_VERIFICATION.md)
- Immediate next action is owner review using the documented smoke
  controls. The branch has no new commits.
