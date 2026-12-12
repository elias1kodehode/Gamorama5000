# Scalable continuous collision detection

Gamorama5000's opt-in CCD advances the world to its earliest impact and
solves that impact and the touching dynamic contact network. The original
policy charges every chronological cut against one world budget. A factory
can exhaust that budget even when each projectile only hits one obstacle.

The original branch is pinned at
`a82cca36d016e8e64752593bfac019090d7d1d4f`. On the reference i9-12900KF
running Windows x64, the historical 256-projectile workload at 240 Hz
committed all 1,440 measured attempts at 4% CCD, 1,028 at 8%, 1,060 at 25%,
and 3 at 50%. It committed zero at 75% or 100%. Every rejected attempt in
those baseline schedules reported the global CCD advance limit. The
rotation-exhaustion fixture separately reported unresolved angular impact.

## Contract

Select the causal-depth policy on a world or physics runtime. The default
policy and ordinary discrete simulation retain their established behavior.

```rust
use gamorama5000_engine::physics::{
    PhysicsError, PhysicsWorld2d, ccd::CcdAdvancement2d,
};

fn configure(world: &mut PhysicsWorld2d) -> Result<(), PhysicsError> {
    let mut ccd = world.ccd_config();
    ccd.advancement = CcdAdvancement2d::CausalGroups;
    world.set_ccd_config(ccd)
}
```

Keep opting CCD in on individual dynamic bodies. A visitor may interact
with a non-opted-in body or prescribed machinery. A body touched by the
solver enters the next CCD candidate discovery under the existing rules.

When an accepted impact reaches a touching network, use all of the
manifolds the current solver will prepare. Dynamic-to-dynamic constraints
connect components within this batch. Static geometry, kinematic motion,
and sensors contribute no solved degree of freedom to a connection.
For each component, compute the greatest incoming causal depth of its
dynamic participants and add one. Give every participant that depth.
An indirect velocity change can therefore propagate the limit to future
participants. If the network splits after a bounce, each subsequent solve
inherits the depth of its participants. A later merge inherits the longer
of its incoming chains, so simultaneous parallel histories each consume
their own work without resetting the serial limit. A resting network can
join several bodies in one solve.

The component union and depth records are private scratch indexed by dense
body row. Ordinary preflight ensures body rows stay stable during the tick.
A component union is ordered by size and dense row for deterministic ties.
A component covers the constraints for a particular solve. Bodies in separate
components still share the world clock and broad-phase search. The engine
does not assume that today's separate groups have disjoint future motion.

The existing `max_advances` setting, 16 by default and admitted in 1–32,
bounds causal depth in the new mode. A separate 256-batch chronological
ceiling limits global cuts. The inherited tree visits, leaf examinations,
candidate processing, angular sample, solver operation, and observation
storage ceilings still apply. Reaching one rejects the entire logical tick.
`PhysicsError::SimulationLimit` identifies world cuts, causal path, or
the global chronological envelope separately. `failed_ccd_work()` exposes
work staged before a failure inside the continuous advancement phase.
Its counts are attempted work and do not imply publication. A new attempt
clears that diagnostic. The recovery counter counts committed ticks that
continued beyond the numeric ceiling the legacy policy would have used.

## Physical invariants

- Integrate each tick's gravity, torque, persistent force and inputs once.
  Capture pose and velocity rollback before the original solving phases.
  Initial warm starts and the discrete velocity solve remain unchanged.
- Keep the single elapsed-time order, original advance integrates, tie
  window, pair ordering, impact solver, and final correction/cache cadence.
  A rebound, velocity transfer, or generated spin triggers a fresh sweep
  of the accepted state. Time-of-impact witnesses are never reused across
  cuts.
- The causal mode reuses an earlier confirmed impact's cutoff as a
  conservative search bound. A fresh moving-face enclosure can exclude a
  candidate only if it proves separation for the entire prefix, including
  the angular simultaneity window and the existing skin. Previously solved
  pairs and all candidates without a proof take the original search.
  Fractions and signed separation tolerances are unchanged.
- A failed logical tick rolls back poses and velocities and publishes no
  new event batch or tick. The scheduler reports input failures separately.
  Inputs already applied follow the existing API rollback boundary.
- Continuous sensors observe only accepted chronological segments. Rotating
  gates, crossing each other's paths, repeated visits, and rebound changes
  share the original segment stream. Published ordering, explicit coverage
  gaps, and final occupancy reporting stay in the existing observer.
- Snapshots save the configured mode and existing solver and observation
  histories. History of attempted group unions, proof results and failed
  advancement work is scratch and is reconstructed on use. Forks have
  independent workspaces and world tokens. There is no new serialized format.

## Alternatives and measured decisions

| Architecture | Investigation and decision |
|---|---|
| Incremental global event queue | Cache entries would need precise invalidation for both bodies and the touching network, plus conservative accounting for advanced floating-point poses, wrap, release state and shortened horizons. An accepted event can change what a future angular interval even means. Retained the within-sweep prefix proof, which reuses a confirmed upper bound while retaining fresh authoritative geometry. No across-cut event cache was retained. |
| Independent clocks | Potentially saves advancement and broad-phase work. An initially disjoint swept pair can become coupled by rebound or transferred spin. A body advanced ahead would need a proven synchronized horizon or a reversible local transaction including sensors. The current component accounting preserves chronological synchronization while giving independent solves their own budget. |
| Adaptive subdivision | A smaller elapsed horizon could reduce candidate search and bound work for complicated contact sequences. It can also alter pose rounding, the angular search partition, and the sensor segment history. Changing the scheduler frequency or reintegrating forces would additionally change the physical inputs. No subdivision retry or time discard was adopted. |
| Hybrid causal accounting and prefix proof | Runs the established advancement with the existing global work guards and a local serial-depth limit. It admits many independent cuts while keeping genuine connected chains bounded. The cumulative-group prototype and the causal-depth version delivered identical outcomes in the initial factory comparison. Depth avoids charging unrelated histories together and uses 12 bytes per reserved body row on the pinned target. Retained as an opt-in policy. |

Box2D documents interpolated first-time-of-impact searches, while Rapier
documents a motion-clamping design and a CCD substep budget. Both illustrate
that CCD architecture includes a policy for remaining time. Gamorama5000
preserves its existing full-tick integration and transactional failure
contract. [Box2D continuous collision overview](https://box2d.org/documentation/index.html)
[Rapier CCD documentation](https://rapier.rs/docs/user_guides/c/rigid_body_ccd/)

Asynchronous rigid body simulation has been studied with explicit
causality violations and rollback. Coincident contacts, non-outdated broad
phase, and chronological publication make independent clocks an independent
research assignment here. [Brian Mirtich, Timewarp Rigid Body Simulation](https://graphics.stanford.edu/courses/cs448-01-spring/papers/mirtich.pdf#page=1)

The 32-depth diagnostic still encountered failures in the high-participation
factory. The separate 255-batch global reference preserved all other limits
and hit the traversal limit in some of the densest schedules. This rules
out increasing a single limit as a general fix. The newly admitted motion
can reach a different difficult state later in a sustained run. The 25%
factory demonstrates a genuine throughput regression for that input
schedule under this opt-in policy.

## Final measurements

The comparison uses the same input schedules in three alternating release
trials. The full report contains phase and work counters, rejection streaks,
memory peaks, mean through maximum step times, and simulated time per process
second. [Comparative results](../evidence/physics-ccd-scalability/comparative-results.md)
[Experiment register](../evidence/physics-ccd-scalability/experiment-register.md)

| 256-projectile workload at 240 Hz | Global committed per trial | Causal committed per trial | Global step P95 | Causal step P95 |
|---|---:|---:|---:|---:|
| 4% CCD | 1,440 / 1,440 | 1,440 / 1,440 | 0.460 ms | 0.470 ms |
| 8% CCD | 1,028 / 1,440 | 1,028 / 1,440 | 1.460 ms | 1.572 ms |
| 25% CCD | 1,060 / 1,440 | 194 / 1,440 | 1.789 ms | 2.740 ms |
| 50% CCD | 3 / 1,440 | 912 / 1,440 | 3.515 ms | 2.781 ms |
| 75% CCD | 0 / 1,440 | 83 / 1,440 | 4.436 ms | 4.436 ms |
| 100% CCD | 0 / 1,440 | 7 / 1,440 | 4.732 ms | 5.144 ms |
| Dense 100% CCD | 0 / 360 | 190 / 360 | 3.881 ms | 5.603 ms |

The 50% run achieved 1.546 simulated seconds per process second with causal
budgeting, up from 0.0034. Six continued ticks per trial occurred during
its 40-attempt warm-up. The resulting histories stayed different during the
measured run. The later 25% history produced a longer rejection streak and
lower throughput, so replay admission should be checked on each application
workload. A separate 100% run with two projectiles per lane committed 388
of 1,440 attempts with causal budgeting and zero with the global policy.

The 60 Hz dense rotor reference retained its 384 impacts, 12 chronological
cuts and 5,592 candidates. Time of impact fell from 4.739 to 2.175 ms median.
The causal solve spent 45.4 µs median tracking dependencies and excluded
1,454 angular prefixes per tick. Separation samples fell from 75,470 to
26,440. Whole-step median fell from 6.648 to 4.094 ms and P95 from 7.385
to 4.637 ms. The candidate median is below a 240 Hz interval of 4.167 ms.
P95, P99 and maximum use roughly 111%, 120% and 127% of that interval.
Reserved CCD bytes in this fixture fell from 560,384 to 545,920 because
the prefix proof reduced predicted-hit storage. The dynamic and mixed
rotor cases were about 2% slower at the median. Default median differences
ranged from −0.2 to +3.1 µs, with the largest proportional increase in the
free-body case at about 1.9%.

Over 182 matrix configurations at 30–240 Hz and 32–512 projectiles, both
policies committed 78 cases and matched per-record results. Causal budgeting
admitted 104 additional cases where the legacy engine hit the advance cap.
All cases repeated deterministically three times. The 384-case translational
matrix, the three 768-case matrices, 6,000 standard replay ticks, 600
observation replay rows and 120 prediction ticks match the pinned baseline.
The 41 angular velocity-limit rejections and 39 sensor gaps keep their
explicit classifications. The causal rotational run also matches the
pinned 768-case matrix.

## Handle rejections in a running application

Use `PhysicsRuntime2d::set_rejection_policy(PhysicsRejectionPolicy2d::PauseOnRejection)`
from the `physics::runtime` module to stop automatically scheduling more
attempts after an engine step rejects. Check `UpdateReport::failure` and
`physics_progress` even when some ticks committed earlier in that update.
Log attempted, committed and rejected calls separately from frame rate and
specify what changed before resuming. A failed input callback does not
count as an attempted engine step. After correcting configuration or the
input/state that caused rejection, an application can manually request one
step while paused or explicitly resume. The scheduler keeps its existing
admission, dropped-tick accounting and default behavior.

## Verify and reproduce

The reference archive recipe changes only the diagnostic global batch
ceiling and emits warm-up records for the factory comparison. Record
physical digests, impact counts and observations for the common prefix.
When a policy rejects a tick that the other commits, compare the subsequent
runs as different physical histories.

```powershell
cargo build --offline --locked --release --workspace --all-targets --all-features --target-dir target/physics-rotational-ccd/candidate-build
python -B benchmark/physics_ccd_scalability.py verify
python -B benchmark/build_ccd_scalability_reference.py
python -B benchmark/physics_ccd_scalability.py reference
python -B benchmark/physics_ccd_scalability.py matrix
python -B benchmark/physics_ccd_scalability.py compare --trials 3 --label final-timings
python -B benchmark/physics_ccd_scalability.py report --label final-timings
python -B benchmark/physics_ccd_scalability.py distributed --trials 1
```

The pinned executables are in `target/physics-ccd-scalability/baseline`.
Build them from the pinned commit using the same release options and copy
the executables from `release/examples` there if recreating the setup.
The final comparison shuffles cases deterministically and alternates
baseline and candidate order. Timed step scopes exclude input scheduling,
logging and fixture construction. Run-level throughput also reflects the
process wall clock including warm-up, scheduling work and output. The
engine's phase timings measure elapsed time in the calling thread.
Per-iteration trig and OS allocation-hook sampling were outside the
measurement granularity.

## Native laboratory

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text,profiling -- --physics-ccd-scalability --preset=9 --causal --count=256
```

The first row selects the nine scenarios. Up/Down changes projectile count,
V changes CCD participation, F changes rate, C switches the budget policy,
S enables sensors, D enables detailed contact tracking, X increases stress,
P toggles play/pause, N single-steps when paused, and R resets. Initial
scenarios can also use `--preset=1` through `--preset=9`, `--hz=240`,
`--ccd=100`, `--global`, `--sensors`, and `--details`. Resetting settings
restarts the scenario. The lab pauses on a rejected step, keeps rendering,
and displays the actual error. Rings mark bodies at the latest published
impact positions. Frame rate, step wall time and CPU draw-submit time are
distinct. GPU execution time is outside the draw-submit measurement window.

For an owner smoke test, compare preset 9 under both policies with the same
inputs. The global case should reject and pause while frames continue. The
causal case should commit ticks and show the recovered counter increasing.
Try the touching bridge and rebound scenes, and switch to the sensor
factory to inspect observation counters. Pause, step once, and reset.
Capture verified workloads with the following command.

```powershell
python -B sandbox/tools/capture_physics_ccd_scalability.py --binary target/physics-rotational-ccd/candidate-build/release/gamorama5000-sandbox.exe
```

The pinned Combined preset independently reproduced the old stall. Its
256-projectile, 240 Hz configuration stopped at 27 committed ticks and kept
rendering near 60 FPS. In the paired 32-projectile Budget test, the legacy
policy paused after one rejection and the causal policy maintained about
240 commits/s. The separate 256-projectile independent-lane capture had
1,192 committed ticks, 100 continued ticks and zero rejections over five
windows. Frame intervals after startup stayed near 16.7 ms. Its step P95
was about 4.8 ms in the final window. Bursts and lower-cost steps together
fit the observed redraw schedule. This demonstration uses independent
lanes and a deliberate relaunch schedule. The sustained machinery
factory results above show the remaining limits of the policy.

The review includes eight other scenario screenshots, both budget-policy
screenshots, the 256-projectile image and baseline stall evidence. The
automated keyboard pass changed budget policy, then committed one manual
step from the paused state. It also checked frequency, participation,
details, sensors, stress, count, reset and resume. The captures are genuine
window pixels from the release executable.

## Subsequent parallel execution study

Profile the prefixes that still require full angular search after pruning.
Freeze one read-only trajectory snapshot for an accepted horizon and attach
canonical pair IDs to proposals from workers. Retain serial deterministic
reduction of candidate order, earliest witness, ties and unresolved
intervals. Enforce existing per-pair and global quotas in the committed
canonical order so thread scheduling cannot change admission. Keep contact
network construction, solver preparation and observation publication on
the original authoritative thread in the first prototype. Separate
isolated-world prediction batching can use independent owned world copies
as a simpler parallel boundary. Measure CPU work, wall time, and deterministic
replays under varying worker counts before proposing production execution.

Suggested commit message is `Scale CCD with causal impact budgets and angular prefix proofs`.

