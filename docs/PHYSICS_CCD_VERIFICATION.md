# CCD verification and handover

The assignment started from the clean development branch at
`64b6ab3913017c90e4c7df9aa31b4802e74a9d99`, with the earlier query,
contact, restitution and impulse work committed. The pre-edit
all-feature suite, executable identity, raw step samples and replay
digests are in the baseline evidence. Dependencies and scene formats
remain compatible. [Architecture comparison](PHYSICS_CCD_RESEARCH.md) ·
[Public API, supported motion and controls](PHYSICS_CCD.md)

## Analytical tests and seeded tunneling matrix

Seventeen focused tests exercise the simulation-integrated path. A
radius 0.25 m disk starts at x = −2 m, travels at +240 m/s, and hits
a fixed wall face at x = −0.05 m in a 60 Hz tick. The center is at
x = −0.30 m and the measured tick fraction is 0.425. The final center
includes the remainder of the tick at the reflected velocity.

| Restitution rule for 0.8 and 0.4 | Effective coefficient | Final vx (m/s) | Final x (m) |
| --- | ---: | ---: | ---: |
| Maximum | 0.8 | −192 | −2.14 |
| Minimum | 0.4 | −96 | −1.22 |
| Average | 0.6 | −144 | −1.68 |
| Multiply | 0.32 | −76.8 | −1.036 |

| Fixture | Observed result |
| --- | --- |
| Elastic disks with initial vx of +240 and −120 m/s | TOI fraction 3.5/6. Equal masses exchanged velocities. For masses 1 and 3 kg, final velocities were −300 and +60 m/s. Momentum and kinetic-energy checks passed at 1e-10 and 1e-8 in their respective units. |
| Translating kinematic wall | Relative impact fraction 0.675, final disk vx −300 m/s and x −1.60 m. The wall kept −60 m/s. A separate wall crossed a flagged stationary disk's path from below, producing +480 m/s at fraction 0.425. |
| Off-center impact and friction | The box's imparted angular velocity matched the single-point impulse equation within 1e-9 rad/s. The separate glancing wall fixture measured mixed friction 0.6, tangent impulse 2/3 N·s and final disk spin −16/3 rad/s. |
| Parallel walls | Four impacts at fractions 0.8/6, 2.4/6, 4/6 and 5.6/6. The disk finished at x = −0.4 m moving at +360 m/s. |
| Dynamic chain and simultaneous corner | A second impact transferred velocity through unflagged disks. An orthogonal corner grouped both wall contacts in one canonical batch. |
| Grazing pegs | Two small pegs produced two sequential contacts, with the second fraction matching independent disk geometry to 1e-12 and final speed conserved to 1e-9 m/s. |
| Translating boxes | The two-point face impact matched fraction 2.15/4.5 and final vx −192 m/s to 1e-7 m/s. |
| Existing contacts | Initial approach, rest and separation produced ordinary discrete observations. A disk hitting a three-box resting stack included its supports and produced no duplicate discrete begins. |
| Limits and runtime | Budget exhaustion and a kinematic rebound above the velocity limit restored the snapshot. Candidate and delivery caps returned explicit errors. Retry, stale activation, repeated spatial queries and one-shot runtime input delivery passed. |

The 384 seeded cases cover all four primitive pairs at 30, 60, 120 and
240 Hz. They vary collider size and thickness, offset and grazing
clearance, restitution, mass, target translation and projectile speed
up to 10,000 m/s, including 0.005 m features and 99,000 m coordinates.
The independent references use axis-aligned face separation or circle
entry geometry and the closed-form normal velocity change. The final
pose advances through the analytical remainder. Raw rows include
kinetic-energy deltas, candidate and advance counts, and failures.

All 336 expected impacts occurred. The discrete endpoints cleared the
obstacle without response in those 336 cases. All 48 non-impact
cases returned zero impacts, with no rejected or false-positive CCD
cases. Maximum fraction, position and velocity errors were
1.11e-16, 1.65e-7 m and 4.99e-6 m/s in the final complete matrix.
[Analytical logs](../evidence/physics-ccd/ccd-analytical.log) ·
[Matrix rows](../evidence/physics-ccd/tunneling-matrix.csv) ·
[Matrix summary](../evidence/physics-ccd/tunneling-summary.json)

## Replay and engine regressions

Locked baseline and candidate executables matched all 6,600 tick
digests across free, sparse, dense mixed, stacks and kinematic bounce
scenes, all restitution rules and both impulse workloads. The
observation comparison runs repeated public shape casts and hashes
detailed manifold motion and impulses plus ordinary contact transitions.
An opt-in test also replays the same CCD world with and without queries.
Bitwise replay is verified for this host and toolchain.

The baseline passed 565 all-feature tests and doctests. The candidate
passed 582 with all features, 476 in the no-default workspace and 345 in
the engine-only no-default run. Formatting, all-target compilation,
strict Clippy with and without optional features, debug and release
builds, nine release geometry and stability regressions and 17 release
CCD tests passed.
[Validation status](../evidence/physics-ccd/final-validation-status.txt) ·
[Replay comparisons](../evidence/physics-ccd/replay/summary.json)

## Sustained release measurements

Measurements used an Intel Core i9-12900KF on Windows 26H2 build
26300.9974 with Rust 1.100.1, x86-64 MSVC. The runners shuffled
cases in seeded order. Every trial ran 256 ticks and excluded its
first 32 ticks. Default cases used twelve trials per executable
and CCD workloads used eight per mode. The CCD workload reset its
projectiles and moving targets between samples. Reset calls were
outside the measured step, and detection maintenance triggered by
those edits remained inside the measured step. CPU timings were
taken without CPU isolation. Values are mean / median / p95 / p99 /
maximum in µs.

| Default workload | Pre-edit release | Candidate release |
| --- | ---: | ---: |
+| 512 free bodies | 5.67 / 5.30 / 6.70 / 6.80 / 286.20 | 5.94 / 5.40 / 6.80 / 7.60 / 271.90 |
| 512 sparse colliders | 112.49 / 114.60 / 127.10 / 164.90 / 488.20 | 110.40 / 111.60 / 127.30 / 168.80 / 1,488.00 |
| Twelve six-body stacks | 93.05 / 90.40 / 105.10 / 141.40 / 493.70 | 92.86 / 90.70 / 103.60 / 131.00 / 506.30 |
| Dense pile | 1,078.90 / 1,059.60 / 1,193.90 / 1,422.30 / 2,547.80 | 1,079.54 / 1,059.10 / 1,194.70 / 1,395.50 / 2,767.50 |
| Four bounce lanes | 1.39 / 1.20 / 1.80 / 3.50 / 45.40 | 1.42 / 1.20 / 1.70 / 3.40 / 94.10 |

The dense default mean changed by less than 0.1%. Sparse mean
decreased by 1.9%. Short workloads and observed maxima show host
variation. The default replay comparison matched every tick.
[Default raw samples](../evidence/physics-ccd/default-steps.csv) ·
[Default timing summary](../evidence/physics-ccd/default-steps-summary.json)

| Workload | CCD disabled | CCD enabled | Mean CCD impacts |
| --- | ---: | ---: | ---: |
+| One opted-in resting body and 10k statics | 325.03 / 313.60 / 429.20 / 611.90 / 1,083.90 | 315.94 / 295.30 / 422.20 / 612.50 / 821.70 | 0 |
| One fast body and 10k statics | 316.60 / 301.40 / 403.00 / 600.80 / 938.50 | 325.42 / 304.20 / 426.80 / 619.40 / 1,618.50 | 1 |
| 192 fast disks | 8.97 / 8.40 / 9.60 / 13.00 / 276.00 | 264.98 / 254.60 / 302.90 / 532.80 / 1,092.00 | 192 |
| 384-lane factory | 232.50 / 222.50 / 278.50 / 487.40 / 966.90 | 852.39 / 811.60 / 1,101.70 / 1,333.10 / 1,871.00 | 128 |
| Factory with detailed contacts | 252.18 / 240.10 / 299.60 / 517.70 / 1,151.90 | 868.34 / 831.90 / 1,100.80 / 1,333.60 / 2,141.80 | 128 |
| Nine rebounds in a tick | 0.84 / 0.80 / 0.90 / 0.90 / 13.00 | 10.47 / 9.70 / 10.10 / 20.50 / 371.70 | 9 |
| Two-advance rejection | — | 4.02 / 3.70 / 3.80 / 4.20 / 340.00 | — |

Before the static-index optimization, the one-fast-body case averaged
836.84 µs, with 484.37 µs in CCD preparation. The optimized case
averaged 325.42 µs, with 16.40 µs in preparation, 0.49 µs in swept
traversal, 0.28 µs in TOI calculation, 1.12 µs in resolution and
79.51 µs in ordinary index synchronization. Peak CCD reserved
workspace fell from 1,531,838 to 11,758 bytes. The optimized path scans
body kinds once per tick, stages moving geometry only and looks up
static colliders through the existing current-pose tree.

In the factory case, 128 of 384 launch bodies were opted in.
The enabled step averaged 384 swept candidates, 320 TOI tests,
128 impacts across two advances and 487,648 bytes of CCD
workspace. Sixty-four conservative candidates were excluded
after boxes acquired angular velocity. Preparation, traversal, TOI
calculation and resolution averaged 365.25, 93.00, 38.14 and
109.64 µs respectively. The factory and many-body results show
the extra cost of staging movers and solving accepted impacts.
The rejection workload reported 1,792 rejections in 1,792
measured calls. It measures the elapsed failing call. Partial
work counters are absent on rejected steps.

```powershell
python -B benchmark/physics_ccd.py
```

[Optimized CCD raw timings](../evidence/physics-ccd/ccd-steps.csv) ·
[CCD counters and stage timings](../evidence/physics-ccd/ccd-steps-summary.json) ·
[Pre-optimization timings](../evidence/physics-ccd/static-index-before/ccd-steps.csv)

## Native verification

The release text-feature executable presented through Vulkan on an RTX
5070 at a captured 1180 × 675 client size. The smoke test verified all
nine scenarios, opted-out equivalence, adjusted rate, speed, obstacle
size, restitution, reset and clean close. The wall scene recorded
discrete x = +2.10 m and continuous x = −2.56 m after one tick. The native
rebound fixture recorded three impacts and the rotation fixture recorded
one excluded pair. Ten screenshots and per-tick control observations
from that successful capture are preserved in the checks record.
Later capture retries encountered Windows foreground activation
failures. The demo's Rust source was restored to the verified
optimized version, and its source and screenshot integrity were checked.
[Native checks](../evidence/physics-ccd/native/checks.json) ·
[Wall](../evidence/physics-ccd/native/wall.png) ·
[Rebounds](../evidence/physics-ccd/native/rebounds.png) ·
[Rotating rectangle](../evidence/physics-ccd/native/rotation.png)

## Follow-up

For rotational CCD, start with a bounded support-distance query under
relative angular motion and a conservative time-of-impact advancement
oracle. Use the rotating lab cases to validate contact normals and
gaps before enabling angular impacts. Separately evaluate swept index
maintenance for many moving bodies and continuous sensor intervals with
their own event semantics.

Suggested commit message

~~~text
Add bounded opt-in translational continuous collision detection
~~~
