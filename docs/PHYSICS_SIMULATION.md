# Production 2D rigid-body simulation

## 009B.2B implementation contract

`PhysicsWorld2d::step` advances one fixed interval and returns an
owned completed-step report. The world starts at tick zero, advances
its checked `u64` tick only on success, and uses seconds represented by
one division of the fixed integer rate. The rate is selected at world
construction. Simulated time is described by the rational tick/rate,
independent of wall-clock and rendering time. 009B.3A provides a
separate integer nanosecond accumulator scaled by the rate, with bounded
catch-up and explicitly reported whole ticks discarded. Requests for
one world step are separate from that scheduling policy.
[Runtime integration](PHYSICS_INTEGRATION.md)

[Parallel angular CCD and independent world prediction](PHYSICS_PARALLEL_EXECUTION.md)

[Parallel contact velocity islands](PHYSICS_PARALLEL_SOLVER.md)

Opt-in event observation uses the solver-input manifolds within the same
rollback boundary. It retains committed history independently of the
collision index and impulse cache. Spatial queries use the current
authoritative poses. [Events and spatial queries](PHYSICS_INTERACTION.md)

Defaults are 60 Hz, gravity [0, −9.81] m/s², eight velocity sweeps,
three position sweeps and warm starting. Admission permits an integer
rate from 30 to 240 Hz, velocity sweeps 1–16, position sweeps 0–3 and
finite gravity components within ±10,000 m/s². Gravity can be changed
between ticks. 009C also permits validated velocity and position
iteration changes between ticks. A real change clears warm-start
impulses while retaining contact event history. Rate and warm-start
mode remain fixed for the world's lifetime. Use the existing production
f64/Y-up numerical domain. [Interactive laboratory](PHYSICS_LAB.md)

Preflight tick arithmetic and live-body/rollback capacity. Back up
the dense rows' poses and velocities only, then apply gravity and
persistent force/torque to dynamic velocities. Detect at current
poses. Prepare canonical physical pairs and scalar rows with resolved
dense body indices under exclusive world access. Capture restitution
targets before warm starting. Warm start matched impulses, sweep
normal then tangent per point, and advance dynamic and kinematic
poses by semi-implicit Euler. Static poses and velocities remain
unchanged. Kinematic bodies contribute prescribed contact velocity
but have zero inverse mass/inertia. Retain only a single signed turn
when angles leave ±2π. Unsupported velocities, positions and
nonrepresentable results produce errors.

Solver impulses share the midpoint of the separate surface witnesses and
preserve their body-local anchors. The world combines the two restitution
coefficients once per manifold. Maximum is the default, and all rules use
a strict closing threshold of 1 m/s.
[Restitution policy and gameplay impulses](PHYSICS_MATERIALS_AND_IMPULSES.md)
With warm starting enabled, a closing corner in a two-point manifold
can lose its positive restitution target when the other row supplies
retained support. That other row must currently have zero target and
match a retained entry with zero target and positive solved normal
impulse. Compute the relative gravity contribution to closing as
`-(gravity · normal) * (dynamicB - dynamicA) * dt`, with the normal
pointing from A to B and each dynamic indicator either zero or one.
Suppress only if that contribution is positive and removing it
leaves a closing speed at most 1 m/s. The calculation uses the same
post-force velocities and arms as preparation. It changes only the
target and preserves external forces, angular and kinematic motion,
and the full original target for impacts outside this rule.

Friction uses the geometric mean and clamps accumulated tangent
impulse against the current normal impulse. Each position sweep
refreshes geometry on the original physical contact pairs. It
recalculates separation from distinct witnesses with 0.002 m slop,
0.25 correction strength, 0.1 m linear target and a 0.1 rad maximum
angular move per responding body per point. Position correction
leaves physical velocities intact and can change potential energy.
Unknown pairs and discrete crossings wait for later contact discovery.

Cache one completed step's continuing physical contacts. Keys use
full world-local collider generations and canonical feature pairs.
Endpoint owner identity and shape, collider-policy, mass and
discontinuous-motion revisions must match. Teleports always advance
the motion revision. A changed external `set_velocity` also advances
it for dynamic and kinematic bodies, while an unchanged command or
ordinary simulation progression preserves it. Require anchor
distances at most 0.025 m and normal dot at least 0.98. Reproject and
bound tangent impulses. Skip warm starting when the current restitution
target is positive. Cache only points whose endpoint continuity survives
the corrected final pose. A retained support point is evidence from the
last completed step and does not establish uninterrupted physical contact.
Disabled warm starting, a missing point or any existing cache invalidation
leaves the original classifier in effect. A gravity edit uses the new
gravity for classification and retains the history. Iteration changes,
teleports and collider revisions follow the same rules as for impulse
matching. Diagnostic detection neither advances cache time nor exposes
solver accumulations.

Preserve the production collision limits. Admit up to 100,000 live
bodies and rollback records, 65,536 physical rows and cache entries,
2,000,000 counted row operations, and 262,144 position/cache geometry
refreshes. At most 65,536 known physical pairs can exist because each
has a row. Preflight from actual manifold/point counts before preparing
and solving any rows. All generation, cache and scratch growth is
bounded and fallible. Production limits use counts and checked
arithmetic. Charge one classification operation per warm-started pair in
addition to the existing per-row matching, application and persistence
charges. Classification reuses the support row's cache lookup and
recomputes closing speed only for a candidate with qualified support and
positive relative gravity. No prepared-row storage or additional cache
vector is required. Profiling is the only wall-clock reader.

Failure before the backup boundary changes no authoritative or
derived state. On later failure, restore every backed-up pose and
velocity, keep tick/handles/ownership and forces unchanged, and
discard the derived collision index and cache history. Retain eligible
scratch capacity for reuse. There is no partial public step report and
no promise to preserve tree topology, cache history or capacity.
After a success, state is published at the new tick. Counts describe
contacts used before integration; the collision-only API always
refreshes to current poses and is the way to query final contacts.

## Public workflow and recovery

Opted-in dynamic bodies can request translational impact advancement
after the ordinary velocity solve. [CCD integration and budgets](PHYSICS_CCD.md)

Opt-in detailed batches publish the pre-integration contact geometry,
pre-warm point motion and final velocity-solver impulses after each
successful tick. [Detailed contact timing](PHYSICS_QUERIES_AND_CONTACTS.md#detailed-contacts)

- Create the default world with `new` or pass a validated
  `StepConfig2d` to `with_step_config`. Read it with `step_config` and
  change gravity between ticks with `set_gravity`.
- Spawn a static floor and dynamic ball using the existing body and
  collider descriptors. Set restitution on the ball's collider
  material. Call `step` once for each requested tick, then use
  `body` to read the pose and velocity. The doctested
  [example](../crates/engine/src/physics/simulation/mod.rs) runs this
  sequence for 60 ticks.
- `completed_ticks` returns the number of successful steps.
  `StepReport` records the interval, work, cache activity and storage
  estimates as owned values. Each position pass counts geometry checks
  on known physical pairs and counts points with applied correction
  separately. Cache geometry checks count the final-pose reevaluations.
  Incompatible, separated or expired entries count as invalidated.
  A matched entry may still expire after integration.
- With `profiling`, `step_profiled` advances the same simulation and
  returns its report plus `StepTimings`. The offset from summed named
  phases to `total` includes untimed bookkeeping and measurement
  overhead. Use ordinary `step` for execution without timer reads.
- A world may contain more bodies through lifecycle APIs than a step
  can admit. Remove excess bodies or reduce overlap, correct unsupported
  numerical inputs, then retry. A pre-backup failure preserves the
  existing derived index and warm-start history. A later failure
  clears them after restoring poses and velocities. Body and collider
  ownership, generations, properties and force values remain intact.

Meters, seconds, kilograms and radians apply to the physics world.
Positive rotation is counterclockwise in Y-up coordinates. Default
materials have restitution zero and friction 0.6. Persistent force
and torque remain set until explicitly replaced. Position correction
does not change velocity, but may change potential energy.

## Correctness and stability

Preserved analytical coverage includes free fall, force, torque,
nonresponding static and prescribed kinematic bodies, equal and
unequal mass restitution, the closing-speed threshold, off-center
angular response, momentum, energy for an isolated elastic impact,
Coulomb bounds, sensors and collision filters. The solver tests also
cover contact expiry and reappearance, property changes, generation
reuse, late rollback of time and state, and equivalent results for the
same logical IDs after dense permutation. Bitwise replay on the
tested target does not imply identical bits across all hardware and
toolchain combinations.

Release stability results use the matching 009A.3 definitions where
comparable. RMS values refer to the settled observation window,
while peak depth and lost-layer counts refer to the recorded run.
Full-precision results and the separate incline and bounce cases
are archived with the [raw stability log](../evidence/009b2b/stability.txt).
The default floor and 2/5/10-box fixtures met their original limits.
Warm four sweeps for five boxes also met those limits with higher
residual motion. Cold eight and the tall-stack cases visibly lose
layers in the numerical traces. The mixed holdout remains active and
finite and is a coverage case rather than a resting guarantee.

| Fixture             | Ticks | Linear RMS (m/s) | Angular RMS (rad/s) | Peak penetration (mm) | Lost layers | Peak points |
| ------------------- | ----: | ---------------: | ------------------: | --------------------: | ----------: | ----------: |
| stack5-warm4        |  1800 |         0.044794 |            0.012776 |                8.1793 |           0 |          10 |
| stack5-cold8        |  1800 |       7.6798e-05 |          0.00014937 |               80.7644 |           4 |          10 |
| stack10-cold8       |  1800 |          0.24103 |             0.27575 |              235.1559 |           9 |          26 |
| stack20-warm16      |  1800 |       8.8572e-18 |          1.2158e-17 |              263.3361 |          19 |          46 |
| ratio100-warm8      |   600 |       1.1422e-17 |           1.888e-17 |              183.4595 |           1 |           4 |
| ratio500k-warm8     |   600 |       6.5247e-07 |          1.3984e-06 |              908.9054 |           2 |           6 |
| circle-floor        |  1800 |                0 |                   0 |                1.0000 |           0 |           1 |
| box-floor           |  1800 |        7.099e-18 |          1.2792e-17 |                1.0010 |           0 |           2 |
| stack2              |  1800 |       2.0584e-17 |          2.1998e-20 |                1.3191 |           0 |           4 |
| stack5              |  1800 |         0.022344 |           0.0069536 |                4.3078 |           0 |          10 |
| stack10             |  1800 |         0.046183 |           0.0089339 |               17.3942 |           0 |          20 |
| mixed-holdout-20813 |   720 |           2.3757 |              1.7686 |              148.2596 |           0 |          79 |

The same circle bounced 11, 15 and 11 times at 30, 60 and
120 Hz in the rate-sensitivity test. An incline held with friction
0.6 and slid with friction 0.1 at the predicted speed. The tunneling
test deliberately crosses a thin obstacle between detections. These
are discrete steps. They provide no CCD, sleeping or island policy.
Deep overlaps, unsupported motion and high contact density can hit
numeric or resource bounds even when individual edits were valid.

Known limitations

Support-conditioned restitution may suppress marginal secondary corner rebounds following a genuine impact. The classifier is a discrete approximation using retained support evidence, not a complete determination of physical impact continuity.

High-restitution rocking at low simulation frequencies remains a known limitation. The extended-floor rectangle fixture at 30 Hz and restitution 0.9 remains active after 1,800 simulated seconds.

## Complete-step benchmark

```powershell
cargo build --offline --locked --release -p gamorama5000-benchmark --example physics_step
& target/release/examples/physics_step.exe moderate 10000
powershell -NoProfile -ExecutionPolicy Bypass -File benchmark/physics_step/measure.ps1
python -B benchmark/physics_step/run.py check
```

Use `check` to audit the existing archive without starting new
measurements or regenerating summary files. It verifies the archived
executable and source hashes and reads the sealed launch records.

The Windows campaign used the i9-12900KF, build 26300.9974, x86-64 MSVC,
Rust 1.100.1 and LLVM 23.1.5, High Performance power plan and verified
child affinity mask 0x1. The timer frequency was 10 MHz. Core class,
temperature and clock variation were outside the measurement.
Setup and output were outside each timed step. For each case three
fresh sequential processes measured eight **evolving** ticks, one cold,
two warm-ups and five steady. Per-case estimates are medians of the
three per-launch medians, with their min/max range. Five steady
samples per process support observed ranges, with too few samples
for meaningful tail estimates. All 60 processes produced eight
rows and passed final-pose structural and finite-state checks.
All-dynamic fixtures also checked total momentum against external
gravity, and free fall checked the closed-form trajectory. The earlier
collision detector's exact and sampled pair oracles remain independent
regressions. The new campaign's final audits do not enumerate all
possible pairs again.

Free fixtures omit colliders. Sparse fixtures move separated circles
at different velocities. Mostly-static moves one in ten. Coherent
uses common velocity. Independent disks start in pairs, and adjacent
boxes in the chain share endpoints across constraints. Resting stacks
include the floor as a body. The mixed fixture exercises circles,
boxes, three body kinds and sensors. Moderate uses close-spaced disks
and sustains many physical pairs. The only 100k cases are bare
integration and sparse circles. The table gives observed steady-tick
ranges across launches. Total contact points include physical and
sensor points. Only physical points become solver constraint rows.

| Fixture       |  Bodies | Colliders |    Candidates | Physical manifolds | Sensor manifolds | Physical constraint rows | Total contact points | Complete steady step in ms (launch range) |
| ------------- | ------: | --------: | ------------: | -----------------: | ---------------: | -----------------------: | -------------------: | ----------------------------------------: |
| free          |   1,000 |         0 |             0 |                  0 |                0 |                        0 |                    0 |                    0.0095 (0.0094–0.0097) |
| sparse        |   1,000 |     1,000 |             0 |                  0 |                0 |                        0 |                    0 |                    0.1133 (0.1128–0.1256) |
| mostly-static |   1,000 |     1,000 |             0 |                  0 |                0 |                        0 |                    0 |                    0.0418 (0.0399–0.0423) |
| coherent      |   1,000 |     1,000 |             0 |                  0 |                0 |                        0 |                    0 |                    0.0432 (0.0431–0.0463) |
| pairs         |   1,000 |     1,000 |           500 |                500 |                0 |                      500 |                  500 |                    0.3143 (0.3120–0.3149) |
| chain         |   1,000 |     1,000 |           994 |                994 |                0 |              1,959–1,988 |          1,959–1,988 |                    1.3048 (1.3032–1.3193) |
| mixed         |   1,000 |     1,000 |       963–992 |            527–540 |            91–95 |                  545–560 |              646–657 |                    0.6768 (0.6617–0.6867) |
| moderate      |   1,000 |     1,000 |   3,280–3,753 |        1,936–2,003 |                0 |              1,936–2,003 |          1,936–2,003 |                    1.5241 (1.4959–1.6060) |
| free          |  10,000 |         0 |             0 |                  0 |                0 |                        0 |                    0 |                    0.1180 (0.1122–0.1319) |
| sparse        |  10,000 |    10,000 |             0 |                  0 |                0 |                        0 |                    0 |                    1.4159 (1.3892–1.5730) |
| mostly-static |  10,000 |    10,000 |             0 |                  0 |                0 |                        0 |                    0 |                    0.5938 (0.5710–0.6188) |
| coherent      |  10,000 |    10,000 |             0 |                  0 |                0 |                        0 |                    0 |                    0.6265 (0.6247–0.6614) |
| pairs         |  10,000 |    10,000 |         5,000 |              5,000 |                0 |                    5,000 |                5,000 |                    3.6494 (3.6147–3.7906) |
| chain         |  10,000 |    10,000 |         9,996 |              9,996 |                0 |            19,706–19,992 |        19,706–19,992 |                 14.1219 (14.0102–14.8702) |
| mixed         |  10,000 |    10,000 | 10,668–10,946 |        5,586–5,886 |      1,004–1,080 |              5,741–6,047 |          6,782–7,165 |                    8.3292 (8.2619–8.7027) |
| moderate      |  10,000 |    10,000 | 33,705–38,242 |      19,799–21,220 |                0 |            19,799–21,220 |        19,799–21,220 |                 17.4743 (16.8607–20.2326) |
| stack         |       6 |         6 |             5 |                  5 |                0 |                       10 |                   10 |                    0.0078 (0.0078–0.0079) |
| stack         |      11 |        11 |            10 |                 10 |                0 |                       20 |                   20 |                    0.0146 (0.0145–0.0146) |
| free          | 100,000 |         0 |             0 |                  0 |                0 |                        0 |                    0 |                    1.4734 (1.3816–1.4941) |
| sparse        | 100,000 |   100,000 |             0 |                  0 |                0 |                        0 |                    0 |                 19.6803 (19.3953–20.8682) |

Representative first and steady medians were 39.122/19.680 ms for
100k sparse, 2.289/1.473 ms for 100k free, 17.571/14.122 ms for
10k chain and 21.058/17.474 ms for 10k moderate. The `scratch_grew`
flag recorded growth in tracked scratch capacity on six of the 15
steady ticks at each moderate size and three at each mixed size. No
other steady tick set the flag. The flag covers rollback, constraints,
cache and retained detector scratch. A zero flag leaves growth in
other detector capacities, including pair and manifold output
buffers, and transient allocations unmeasured.

| Estimated bytes, live / reserved at launch 1 tick 8 |               100k free |             100k sparse |             10k chain |           10k moderate |
| --------------------------------------------------- | ----------------------: | ----------------------: | --------------------: | ---------------------: |
| Bodies                                              | 14,800,000 / 14,800,000 | 14,800,000 / 14,800,000 | 1,480,000 / 1,480,000 |  1,480,000 / 1,480,000 |
| Colliders                                           |                   0 / 0 |   8,400,000 / 8,400,000 |     840,000 / 840,000 |      840,000 / 840,000 |
| Checked geometry                                    |                   0 / 0 | 16,000,000 / 20,971,520 | 1,600,000 / 2,621,440 |  1,600,000 / 2,621,440 |
| Tree                                                |                   0 / 0 | 11,199,944 / 11,199,944 | 1,119,944 / 1,119,944 |  1,119,944 / 1,119,944 |
| Detector output before discard                      |                   0 / 0 |                   0 / 0 | 1,919,232 / 3,145,728 |  4,473,760 / 7,340,032 |
| Retained detector scratch                           |                   0 / 0 |          0 / 16,001,088 |         0 / 2,622,528 |          0 / 2,622,528 |
| Rollback                                            |   4,800,000 / 4,800,000 |   4,800,000 / 4,800,000 |     480,000 / 480,000 |      480,000 / 480,000 |
| Constraints                                         |                   0 / 0 |                   0 / 0 | 4,238,080 / 4,239,576 | 6,620,640 / 12,354,576 |
| Two cache vectors                                   |                   0 / 0 |                   0 / 0 | 2,640,712 / 5,438,640 | 2,883,200 / 10,770,656 |

Live counts describe the completed step's working-set snapshot.
Detector output counts precede discard at the publication boundary.
Scratch vectors are retained where possible. The first 100k sparse
bulk build also requested 400,000 transient bytes for ordering
colliders. Estimated bytes exclude allocator overhead, executable
memory and process stack. Cache capacity includes two vectors.
Rollback copies 48 bytes per body on the measured target.

### Measured cost drivers

- **Sparse tree work.** At 100k moving colliders, maintenance took
  11.704 ms, traversal 3.565 ms and checked geometry refresh 1.972 ms.
  At tick 8 the run reinserted 31,168 escaping bounds. 009B.2A measured
  14.66 ms for detection alone on a differently advanced 100k fixture,
  with 5,195 reinsertions at its final pass. The evolving production
  step also integrates gravity and velocities, so the difference
  cannot isolate simulation overhead. Sparse geometry staging retains
  16.00 MB in addition to the 20.97 MB reserved for checked geometry.
- **Contact-heavy work.** For 10k moderate, position correction took
  5.279 ms and velocity solving 2.825 ms. Narrow-phase generation,
  canonical ordering and traversal took 1.861, 1.514 and 1.477 ms.
  Cache matching and refresh took 1.211 and 1.358 ms. The previous
  collision-only 10k moderate run processed 39,400 candidates and
  19,799 contacts at its sampling boundaries, with similar 1.524 ms
  ordering and 1.847 ms narrow-phase medians. The current evolving
  fixture's candidate count falls while its eventual physical count
  grows. The full step performs more geometry work in correction and
  cache refresh than initial narrow phase alone.
- **Coupled response.** At 10k chain, position correction took 4.453 ms
  and velocity sweeps 4.166 ms, with a further 1.149 ms matching cache
  and 1.416 ms refreshing it. This differs from the 009A.3 prepared
  kernel, whose warm-eight sweep medians at 10k points were 1.201 ms
  for independent disk contacts and 2.088 ms for the two-point chain.
  The current chain has roughly 20k points. Historical samples restored
  prepared states, supplied candidate pairs and used different storage
  and timing boundaries. The historical integrated reference five-stack
  was 7.9–8.2 μs using brute force; this benchmark measures 7.8 μs
  with the production tree and evolving ticks.
- **Rollback overhead.** The combined preflight and copy median was
  0.509 ms for 100k free out of 1.473 ms total. At 100k sparse it
  was 0.576 ms out of 19.680 ms. Treat these as combined overhead;
  they do not isolate allocation or copy cost. The 10k chain stays
  below the 16.667 ms physics-only budget at the median on this host.
  The 10k moderate and 100k sparse medians exceed it before any
  renderer or application work. These ranges do not establish an
  engine-wide maximum supported scene size.

The exact per-stage values, counts, memory, process variation, raw
attempts, environment and executable seal are under
[evidence/009b2b](../evidence/009b2b). Restore the archived executable
to its original target path before resuming a sealed campaign if the
build output is missing. Rebuilding without an identical hash starts
a new benchmark identity. Reproduce comparisons with the same fixture
geometry and motion, phase boundaries, host conditions and sampling.

### External review correction

The current runner audits cache hits, misses and rejections as three
separate outcomes. Their sum equals the number of physical constraint
rows. All 480 sealed observations recorded zero rejections, so the
correction leaves the historical measurements valid. The original
runner and all campaign artifacts remain in the sealed archive.

## Verification

Workspace format, locked offline all-target/all-feature compilation,
strict Clippy, tests, doctests and release build passed. The full
workspace had 322 passing tests and six ignored. Engine no-default-
features checks and strict Clippy passed, and its debug and release
suites each had 206 passing tests and four ignored. The standalone
historical geometry, broad-phase and solver suites had 13, 39 and 17
passes. Verification of the H001 evidence archive covered 16,875 files
and 3,864 directories, totaling 459,296,312 bytes. The headless
benchmark and doctest exercise the public lifecycle without a native
window. All raw results, including the interim compile log, are preserved.
