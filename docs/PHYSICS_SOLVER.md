# 2D contact solver investigation

## 009A.3 phase A contract

This headless experiment uses Rust's standard library and the checked
009A.1 geometry and 009A.2 reference enumerator. Production ownership
and API decisions remain proposals. The 009A.2D tree recommendation is
the proposed production starting point, subject to owner acceptance.

### State, signs and supported inputs

All scalars are `f64`. World positions are meters, time is seconds, mass
is kilograms, force is newtons, torque is newton-meters and angles are
radians. Y points up and positive rotation is counterclockwise.
The body origin, collider origin and center of mass coincide for these
single, centered shapes. The equations use center-of-mass lever arms
and extend to displaced collider origins if transforms and inertias
are supplied in a future design.

Dynamic bodies have finite positive mass and inertia, integrate gravity,
external force and torque, and respond to impulses. Static bodies have
zero velocity. Kinematic bodies advance at prescribed linear and angular
velocity. The latter two have zero solver inverse mass and inertia.
One collider per body gives a unique live slot. Full slot/generation
identities order and key contacts. The checked geometry accepts a
`u32` tie identity, so its order uses the unique *live* slot, which agrees
with full collider ordering for distinct live slots. Cache keys include
both full IDs, both shape revisions and the canonical pair of local
features of the two witnesses.

For a solid disk, integrating `r² dm` over its area gives `I = mr²/2`.
For a uniform rectangle with side lengths `w, h`, the averages of
`x²` and `y²` are `w²/12` and `h²/12`. Thus `I = m(w²+h²)/12`,
or `m(hx²+hy²)/3` for half extents. Analytically check both and use
derived inertia throughout fixtures.

Initial input limits are `|coordinate| ≤ 100,000`, radius and half
extents `[0.005, 100]`, mass `[0.01, 10,000]` and derived inertia
`[10⁻⁷, 10⁸]`. Angles are initially in `[-2π, 2π]` and are reduced
to a single turn during stepping. Velocity components and angular
speed are bounded by 10,000 in their respective units. Force and
torque components are bounded by 10⁸. Restitution is in `[0, 1]` and
friction in `[0, 4]`. Supported fixed steps range from 1/240 s through
1/30 s. Ordinary experiments exercise meter-scale bodies and ratios
through 100:1. Smaller/thinner/larger shapes, large coordinates and
larger mass ratios remain numerical stress workloads. These bounds
admit inputs for testing. They give no guarantee of iterative stability.
Reject invalid descriptors, commands, duplicate live slots, impossible
references, nonfinite intermediate outputs and unusable effective
mass. Geometry errors carry their original error and end the observation.
A failed step invalidates the experimental world. Publish only completed
steps and treat rollback and failure recovery as production design work.

### Velocity constraints

Let `cross(u,v) = ux vy − uy vx`, `perp(u)=(-uy,ux)` and
`ω × r = ω perp(r)`. A contact has a unit normal `n` from A toward B,
tangent `t=perp(n)`, and signed separation
`s=dot(witness_b-witness_a,n) ≤ 0`. Preserve both surface witnesses and
local features. Convert each witness to its own body-local anchor
with inverse rotation about the center of mass. The common velocity
impulse point is the midpoint of the two witnesses. Compute `ra,rb`
from this common point. This applies both normal and friction impulses
along one line of action, so the net linear impulse and net angular
impulse around any common origin are zero for two responsive bodies.
Applying friction separately at the two penetrated witnesses would
introduce a couple. The midpoint approximates the application point
of separated surfaces within an overlap, with the largest lever-arm
error in deep overlap. Position correction uses the two separate
surface anchors instead.

`v_rel = vb + ωb perp(rb) − va − ωa perp(ra)`. For each unit direction
`d`, the inverse effective mass is
`K = invMa + invMb + invIa cross(ra,d)² + invIb cross(rb,d)²`.
Two immovable bodies have no row. A responding row with nonfinite
`K` or `K ≤ 10⁻¹²` is unsupported. Use `1/K` to convert a relative
velocity change to impulse. For each point, normal precedes tangent
in every Gauss–Seidel sweep. Use `λn' = max(0, λn+(target−vn)/Kn)`
and then `λt' = clamp(λt−vt/Kt, −μ λn', μ λn')` with updated body
velocities. Apply only accumulation differences. A and B receive
`−J` and `+J` at the common point. The angular change is
`invI cross(r,J)` with the body's signed impulse. Scalar rows
preserve two contact points. The one-point comparison retains the
first canonical feature pair and its real witnesses, introducing an
asymmetric lever arm for flat contacts, which is an explicit property
of that approximation.

Before any impulses, set `target = −e vn0` if `vn0 < −1 m/s`,
otherwise zero. These solver comparisons use maximum restitution and
geometric-mean friction. Production worlds default to the same rules
and allow selecting another restitution rule.
[Production material policies](PHYSICS_MATERIALS_AND_IMPULSES.md)
The geometric mean
makes a frictionless material remove tangential coupling. The
threshold suppresses small resting gravity steps, including at 30 Hz.
Impacts exceeding it can occur on a persistent point. Any cached
impulse for that point is skipped for the impact. Individual targets
compete in simultaneous contacts, so single-impact energy equations
do not imply exact total energy for a network.

### Ordering, persistence and correction

Resolve full identity to dense body indices once during preparation.
Sort by canonical full collider pair then feature pair. A separate
reverse-order setting deliberately changes numerical sweep order.
On stable inputs of the same identities, permutations of incoming
pairs, points and dense storage must produce the same per-ID state.
The two bodies are accessed using safe disjoint mutable borrows
while the solver owns exclusive access. No lifecycle change is
permitted from preparation through completion.

The cache retains only the last completed step's continuing contacts.
Match full IDs, shape revisions and features, and require matching
motion revisions, kind, mass/inertia and material. A teleport changes
the motion revision. Require at most 0.025 m drift in each local anchor
and a normal dot product of at least 0.98. Project the old tangent
impulse into the new tangent orientation and clamp both accumulations
before application. Skip restitution impacts. Leave no entry for
an absent point, including separation after pose integration. No
cache is shared across independent fixed-step runs or rates.

After velocity solving, advance dynamic and kinematic poses with
semi-implicit Euler. Correct only pairs discovered as contacts at
the start of the step. Refresh their geometry at the start of each
position sweep and form separate body-local anchors for that sweep.
For each successive point recalculate its world anchors and signed
separation under the refreshed normal. Use a normal pseudo-impulse
`min(0.10 m, 0.25 max(0, −s−0.002 m))/K`, limited further so
each responding body's angular change is at most 0.10 rad per point.
Move the centers and rotate using separate witness lever arms.
Position correction changes pose and can change potential energy.
Velocities stay intact. Released contacts get no correction. New
overlaps, including overlaps created by correction, enter the solver
on the next fixed step. This bounded pass cannot repair arbitrary
deep overlap in a single step. An after-step independent audit on
small fixtures can discover new overlaps without feeding them into
the current solver. Current-pose discovery permits discrete tunneling.

### Preregistered experiments and limits

- Primary `dt = 1/60 s`. Selected resting and bounce fixtures run
  independently at 30 and 120 Hz for the same simulated time.
  Debug analytical fixtures use scaled error tolerance
  `2e-10 × max(1, |expected|)`. Normal nonnegativity, feasible
  tangent accumulation, finite validated body state, body kind and
  input ownership are hard invariants. Complementarity is reported as
  `|λn (vn−target)|`, closure as `max(0,target−vn)`, and sticking
  residual as `|vt|` strictly inside the cone. A saturated friction
  row can slide. Record maximum and sum penetration beyond slop.
- Development uses the floor circle, flat box, 5-stack, incline
  and churn. Primary named variants are warm 4/3/two points,
  warm 8/3/two, warm 8/0/two, warm 8/1/two, cold 8/3/two,
  warm 8/3/one and warm 16/3/two, where the numbers are velocity
  and position sweeps. Select one-sweep and reverse-order diagnostics
  for difficult stacks. Run a core default trace on each fixture
  and a targeted matched subset of the variants. Reserve a mixed
  network with seed 20813 and a staggered difficult 12-box stack
  for independent confirmation without retuning. Use 30 simulated
  seconds for primary floor and stack baselines and selected
  confirmation. Shorten development and fast transient traces.
- Resting metrics use the last 5 simulated seconds of tests at
  least 10 s long, with RMS and max speeds over every responding body
  and sample. Settling requires 1 s continuously below 0.05 m/s and
  0.08 rad/s using maximum per-body speed. Primary flat floor and
  equal-mass 2/5-box stacks target RMS linear ≤ 0.05 m/s, RMS angular
  ≤ 0.08 rad/s, max settled penetration ≤ 0.025 m and no lost layer.
  The 10-box stack targets RMS linear ≤ 0.10 m/s, RMS angular
  ≤ 0.15 rad/s, settled penetration ≤ 0.04 m and no lost layer.
  A lost layer means a box's center drops more than half a box
  height from its initial elevation in the settling window in the
  vertical stack fixtures. The 20-stack, imbalanced masses,
  numerical extremes and confirmation cases report quantitative
  outcomes without implying a stability guarantee.
- Cap one world at 20,000 bodies, 10,000 manifolds, 20,000 contact
  points/rows/cache entries, 16 velocity and 3 position sweeps.
  Run at most 7,200 simulation ticks, 80 million point-sweep visits
  or narrow-phase pair requests combined per launch, and 96 bodies
  for quadratic integrated discovery. Use checked counters with
  bounded capacities. Cap wall time at 30 seconds per launch
  and planned raw evidence at 128 MiB. Preserve any failed
  observation and log its last completed tick. Iteration counts
  stay fixed within each observation.
- Performance uses separated sets of 100, 1,000 and 10,000 actual
  points, where feasible. Measure independent pairs with one point
  and connected prepared networks with two points per manifold,
  plus a small integrated stack. Restore the same initial physical
  state for each measured trial. Run 8 warm-up and 24 measured
  trials and three fresh processes for representative prepared
  and integrated configurations. Report min, max, mean, median
  and nearest-rank p95 with at least 20 samples, p99 with at least
  100. Keep diagnostic sweep scans outside the timed velocity
  solve. Report live and reserved memory with capacities and
  growth observations. Timings are CPU costs and remain separate
  for prepared and integrated workloads.

The projected impulse and temporal-coherence background follows the
published sequential-impulse method. The separate bounded position pass
has the same velocity/pose distinction as nonlinear position correction.
The numerical thresholds and experiment matrix are local decisions.
[Iterative Dynamics with Temporal Coherence](https://box2d.org/files/ErinCatto_IterativeDynamics_GDC2005.pdf) ·
[Sequential Impulses, GDC 2006](https://box2d.org/files/ErinCatto_SequentialImpulses_GDC2006.pdf) ·
[Solver2D](https://box2d.org/posts/2024/02/solver2d/)

## Implementation and verification

The standalone executable is in `investigations/physics-solver/`.
`body.rs` owns checked centered descriptors and force/pose integration.
`response.rs` implements relative point velocity, effective mass and
equal and opposite impulses. `solver.rs` builds explicitly ordered
point rows, resolves dense indices once and performs bounded projected
sweeps. `cache.rs` holds two reusable vectors for previous and next
completed entries. `position.rs` refreshes geometry for known pairs
and corrects poses. `world.rs` controls lifetime, discovery, solve,
publication and diagnostics. The experiment uses the existing reference
enumerator through its Rust module and imports the checked geometry
modules by path. Both source sets are protected by hash.

Rust's exclusive `&mut [Body]` borrow prevents another operation from
mutating the body storage during the solve. The prepared rows contain
indices into that slice. `get_disjoint_mut` validates two distinct indices
and yields the pair of exclusive element borrows without unsafe code.
Lifecycles run at tick boundaries. The experiment rejects stale command
IDs and retired generations and cannot resume a poisoned world after
an error during stepping. The simulation records the last completed tick.

The complete sealed campaign contained 110 launch records, all terminal.
There were 108 completed observations and two expected input rejections
(600 Hz and an over-budget duration). No measured trace exited with a
geometry error, deadline or nonfinite state. Stability targets still
failed in several completed traces. The Python audit verified 55
analytical rows, 92,100 simulation ticks and 792 measured performance
samples. The archive preserves 61,088,521 raw bytes. The five short
development runs covered floor circle, floor box, 5-stack, static
incline and contact churn. The 5-stack was unsettled at 3 s, and its
longer planned comparison retained the original parameters.

### Response, restitution and friction

| Analytical observation | Verified result |
| --- | --- |
| 1:1 and 1:3 head-on at restitution 0, 0.5 and 1 | Final relative normal speeds 0, 1.5 and 3 m/s from 3 m/s closing. Closed-form body velocities, momentum, energy loss and spin passed. |
| Off-center common point | Effective inverse mass 2.25 kg⁻¹. Angular speeds +2.667 and −5.333 rad/s, with total angular momentum −1.5 kg·m²/s and kinetic energy 11.25 J conserved. |
| Static wall | Incoming 0.99 and 1.00 m/s stopped. At 1.01 m/s and restitution 1 the body rebounded at 1.01 m/s. Stationary and separating cases passed. |
| Glancing friction with μ = 0.5 | Normal impulse 2 and tangent impulse 1 kg·m/s. The body retained 4 m/s horizontal speed and picked up −4 rad/s spin, with final kinetic energy 9 J from 14.5 J. |
| Prescribed kinematic boundary | Normal impact changed the dynamic velocity to −2 m/s and preserved the prescribed −2 m/s boundary velocity. |

Automated checks also verify geometry with one and two points, cancelling
torques for symmetric impulses, the reduced tangent bound after a smaller
normal accumulation, tangent reversal, zero friction, invalid descriptors,
an unusably small inverse effective mass and double-borrow rejection.
Analytical thresholds on scalar response use the preregistered scaled
tolerance. The gravity-slide test also compares the first 0.2 s with
`vx = 4 − 0.5 g t` within 0.02 m/s for the discrete two-row contact.
The integrated slide stopped by 0.82 s and traveled 1.598 m. On an incline
with tangent slope 0.3, μ = 0.6 held and μ = 0.1 slid, matching the
sign and early magnitude of `g(sin θ − μ cos θ)`. The moving platform
imparted 0.49 J of measured boundary work, and the resting-on-platform
box moved at the platform's prescribed 0.7 m/s with 0.245 J of kinetic
energy. The rest metrics are world-frame speeds, so this fixture is
expected to remain above the linear resting threshold.

The force-work column measures the kinetic-energy change during the
external force and torque kick, including gravity. The prescribed-work
column sums the contact impulse dotted with the prescribed boundary
velocity with the sign for work on the responding bodies. Correction
potential is measured between the advanced pose and corrected pose.
Read these with the stored kinetic and gravitational potential series.
The force-kick total alone is not a discrete mechanical-energy balance.

For the falling circle, exact ballistic contact would occur at 0.713922 s.
The observed discrete contacts were at the following last integrated
poses, with another gravity kick before impulse preparation. Bounce counts
report positive targets above the 1 m/s suppression threshold in eight
simulated seconds, including small subsequent contacts if they requalify.

| Rate | First contact pose time (s) | Circle center then (m) | Incoming speed (m/s) | Outgoing speed (m/s) | Positive targets |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 Hz | 0.7000 | 0.482100 | 7.1940 | 5.7552 | 11 |
| 60 Hz | 0.7167 | 0.422150 | 7.1940 | 5.7552 | 15 |
| 120 Hz | 0.7167 | 0.451444 | 7.1123 | 5.6898 | 11 |

Every audited positive target resulted in vertical speed agreeing with
`e × closing speed` to within `8.89e-16 m/s`. Peak penetration was
0.179, 0.0779 and 0.0486 m respectively. Differences in bounce sequences
reflect discrete discovery, semi-implicit integration, within-step
force timing, and eligibility at the threshold. They do not imply an
error in the measured single-row restitution equation. Simultaneous
contacts can have incompatible targets and receive iterative outcomes.

### Resting, stacking and persistence

Settled-window RMS linear and angular speeds span all dynamic bodies
and ticks in the final five simulated seconds in traces at least 10 s
long. Peak penetration covers the entire trace after correction.
The settle column records the first *continuous* qualifying second.
That interval can precede later motion. Lost layers count the worst
drop below the assignment's half-box-height criterion when a
vertical stack has an expected layer. The full per-step series keeps
displacement, angle, pre/post depth, residual, contact and energy
observations.

| 60 Hz trace | Setup | Settle starts (s) | RMS v (m/s) | RMS ω (rad/s) | Peak depth (mm) | Lost layers, worst | Rest target |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| Floor circle | Warm 8/3 | 0.017 | 0 | 0 | 1.00 | — | Pass |
| Flat box | Warm 8/3 | 0.017 | < 1e-16 | < 1e-16 | 1.00 | — | Pass |
| Rotated box | Warm 8/3 | 0.867 | < 1e-16 | < 1e-16 | 14.9 | — | Observed |
| 2 boxes | Warm 8/3 | 0.017 | < 1e-16 | < 1e-16 | 1.32 | 0 | Pass |
| 2 boxes | Cold 8/3 | 0.017 | 0.0237 | 0.0315 | 3.11 | 0 | Pass |
| 5 boxes | Warm 4/3 | — | 0.0448 | 0.0128 | 8.18 | 0 | Pass |
| 5 boxes | Warm 8/3 | 8.38 | 0.0223 | 0.0070 | 4.31 | 0 | Pass |
| 5 boxes | Cold 8/3 | 9.25 | 0.000077 | 0.000149 | 80.8 | 4 | Fail |
| 5 boxes | Warm 16/3 | 0.050 | < 1e-15 | < 1e-15 | 2.44 | 0 | Pass |
| 10 boxes | Warm 4/3 | 1.07 | 0.0649 | 0.0121 | 34.7 | 0 | Pass |
| 10 boxes | Warm 8/3 | 0.483 | 0.0462 | 0.0089 | 17.4 | 0 | Pass |
| 10 boxes | Cold 8/3 | 17.63 | 0.241 | 0.276 | 235 | 9 | Fail |
| 10 boxes | Warm 16/3 | 0.233 | 0.0240 | 0.0050 | 6.69 | 0 | Pass |
| 20 boxes | Warm 8/3 | 11.8 | < 1e-16 | < 1e-16 | 246 | 19 | Collapsed |
| 20 boxes | Warm 16/3 | 18.5 | < 1e-16 | < 1e-16 | 263 | 19 | Collapsed |
| Pyramid | Warm 8/3 | 0.017 | < 1e-16 | < 1e-16 | 1.35 | — | Observed |

With one velocity sweep, stacks of five and ten lost four and nine layers.
The eight-sweep 5-stack had 17,396 cache hits, 604 misses and 581 invalidated
entries. With sixteen sweeps it had 17,972 hits and 28 misses. This change
is consistent with tighter resting contact. A cache hit means the key and
continuity checks passed, including for a stored zero impulse. Rejected
matches are tracked separately from missing keys. In the 12 s churn trace
there were 1,159 hits, 25 misses, four rejected matches and 24 invalidations.
It exercises same-pose teleports, shape and mass replacement, removal and
slot reuse. Direct tests also verify incompatible anchors/normals,
material/body changes, matched reapplication and expiry on separation.

At all three rates, floor and 5-stack passed the ordinary targets.
The 5-stack RMS was 0.00000165 m/s at 30 Hz, 0.0223 at 60 Hz and 0.0131
at 120 Hz. Peak depths were 11.1, 4.31 and 2.63 mm. This is evidence
of step-rate sensitivity and nonlinear contact transitions rather than
a monotone ranking of rates. All three have independent starting state
and no cache transfer across step sizes.

### Convergence and ordering

For rigid normal rows, the desired complementarity is `vn ≥ target`,
`λn ≥ 0` and `λn(vn − target) = 0`. The experiment reports maximum
negative normal accumulation, closure, absolute complementarity, friction
bound violation and slip of interior (sticking) tangent rows. Closure and
sticking are in m/s, the complementarity product is in joules, and impulse
violations are in kg·m/s. All observed impulses remained feasible. The
sampled per-sweep residual series covers ticks 1–16, each simulated second
and the final tick, with the final sweep residual retained for every tick.
Sweep zero is measured after cache application, where enabled.

At seed 1729 and 60 Hz, the 5-stack provided 46 observations per sampled
sweep. Maximum closing residual was **1.738 → 0.300 → 0.0941 → 0.0662
m/s** at sweeps 0, 1, 4 and 8 for warm 8/3. The median dropped from
0.00466 m/s to 0.00320. The corresponding cold median was 0.185 before
sweeping and 0.0216 after eight sweeps. These long traces evolve
different physical states. The first ticks begin matched, and traces
should be read with the stability and layer observations. Warm 16/3
reached peak final closure 0.0246 m/s. Sixteen is a measured reference
budget with residual, so it does not represent an exact solution.

Permuting dense body storage produced identical 64-bit per-ID digests
on all 1,800 5-stack ticks. A focused test also permutes incoming pairs
and manifold points and reverses canonical input endpoints. Reversed
experimental velocity order diverged immediately and settled at 0.10 s
in this fixture. The results justify an explicit stable order and
show that another valid order can change physical behavior. Float
operation and platform differences remain outside these guarantees.

### Position correction and point-count comparison

After pose integration, correction visits only pre-existing current-pose
contacts. The integrated audit independently rediscovers post-advance
and post-correction overlap so newly created overlaps remain visible.
The standalone tunnel fixture crossed the floor in the first 60 Hz
step, from center y = 1.5 m to −1.5 m, without an impulse. A second
contact can occur after the crossing, which is distinct from blocking
the crossing. The narrower test also verifies a newly overlapped pair
receives no correction until the next step.

| Initial overlap | Position sweeps | Peak post (m) | Final post (m) |
| --- | ---: | ---: | ---: |
| Circles | 0 | 0.620 | 0.620 |
| Circles | 1 | 0.537 | 0.00200 |
| Circles | 3 | 0.358 | 0.00200 |
| Boxes | 0 | 0.560 | 0.272 |
| Boxes | 1 | 0.458 | 0.00200 |
| Boxes | 3 | 0.277 | 0.00200 |

With correction enabled, the overlap-circle trace accumulated +2.76 J
of correction-related potential energy. Tests verify correction changes
no physical velocity in the same step. The linear and angular bounds are
per point and sweep. Summed pose changes can exceed them as intended.
On the 5-stack, 0, 1 and 3 position sweeps at warm 8 reached peak depths
8.95, 5.28 and 4.31 mm. The one-pass trace reached a quieter long-time
state than three passes on this one fixture. Correcting more strongly
does not necessarily improve stack behavior. Velocity bias remains
outside the implemented solver.

Keeping the first canonical manifold point alone made the flat box rock
and repeatedly interpenetrate. It never settled and had **5.25 rad/s**
settling-window RMS angular speed and **1.026 m** maximum depth. The
two-point flat body had RMS angular speed below `1e-16 rad/s` and 1.001 mm
maximum depth. The rotated box also failed to settle with one point.
One-point 2/5/10 stacks lost 2/5/10 layers. Retaining both points
represents a contact patch's torque support. These data specifically
compare selection of a real single feature against the two scalar rows.
A synthetic center contact could act differently and remains unmeasured.

### Stress and independent confirmation

| Fixture, warm 8/3 | Outcome |
| --- | --- |
| 10:1 heavy-on-light | Kept both layers, 4.72 mm peak depth. Cold eight lost the upper layer. |
| 10:1 light-on-heavy | Kept both layers, 1.01 mm peak depth. |
| 100:1 heavy-on-light | Lost upper layer with eight. Sixteen kept both with 108 mm peak and 39.7 mm settled peak, so the ratio remains a stress case. |
| 500,000:1 | Up to two lost layers and 0.909 m observed depth despite finite state. |
| 0.005 m-radius, 0.01 kg circle | Rested with 0.10 mm overlap. The 2 mm slop is large relative to this shape. |
| 40 m-radius, 10,000 kg circle | Rested with 1 mm overlap on the large floor fixture. |
| 10 m-wide, 0.012 m-tall box | Rested with 0.050 mm overlap. This flat case has limited angular stress. |
| Near-coincident equal disks | Initial depth 1 m, first corrected depth 0.700 m and final depth 2 mm. |
| Flat box at (90,000, −90,000) m offset | Stayed finite and rested with 1.001 mm overlap. |
| Dense 36-circle network | Peak 66 prepared points. Late RMS speed 1.39 m/s and angular speed 2.96 rad/s. |
| Reserved mixed-shape network, seed 20813 | Finite, peak 79 rows. Warm reduced settled-window depth from 31.8 to 6.82 mm, while RMS speeds were 2.32 m/s cold and 2.38 m/s warm. Neither settled. |
| Reserved staggered 12-box stack, seed 20813 | Zero lost layers. Warm eight achieved 8.72 mm peak depth and 0.00882 m/s RMS speed. Sixteen achieved 5.26 mm and 0.00714 m/s. |

Some dense network bodies spread off the finite floor, so the late
world-frame RMS includes dynamic bodies in free motion. The data do
not isolate slow convergence from physical dispersal in that metric.
Within the initial network the warm mixed holdout reduced residual
penetration relative to cold, while retaining substantial motion.
The independent staggered stack remains standing even though the
taller, aligned 20-stack collapses. No parameters changed after the
campaign freeze or after reserved-seed access.

## CPU performance and memory

The measurements used Windows build 26300.9974 on the Intel Core
i9-12900KF desktop with 24 logical CPUs and 34,163,974,144 physical
bytes. The harness sequentially pinned its process and verified an
inheriting child's mask `0x1`. The logical CPU's core type is unknown.
The High Performance power-plan GUID stayed
`8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`. The recorded clock has
10 MHz frequency, and the compiler was Rust 1.100.1, LLVM 23.1.5,
`x86_64-pc-windows-msvc`, edition 2024, `opt-level=3` and
warnings denied. Temperature, clock throttling and sustained background
load were not measured. Phase environment files record available RAM
and the most CPU-active process names by cumulative CPU time.

The independent-pair workload provides disk contacts between otherwise
unrelated bodies. The chain provides two-point box contacts between
neighbors, with each interior body written by two constraints. Both
provide a deterministic shuffled candidate list, checked geometry and
initial closing velocities. They isolate supplied-pair processing from
broad phase, and omit pose advancement and position iterations. The
prepared trials restore initial poses and velocities, then apply a
deterministic velocity amplitude schedule. The initial cached state
was solved with a different prescribed amplitude. Prepared cache
publication uses the same known geometry at unchanged poses. The
integrated fixture rebuilds an independent 5-stack, warms eight actual
steps and measures the ninth. It includes the reference pass, force
and pose integration, position correction and refreshed end-pose cache.
Independent pairs and shared-body chains differ in memory access and
velocity dependencies, so their costs per point need not agree.

Each workload/configuration has three fresh processes, eight
unmeasured warm-ups and 24 measured trials per launch. Prepare,
ordering and identity resolution are timed separately. The ordering
stage includes flattening and the canonical sort. Geometry on the
integrated path includes its own endpoint lookup. The velocity stage
includes post-sweep motion validation, and its normalized per-sweep
time is that full stage divided by actual rows and sweeps. No
per-sweep residual scans, output formatting or state restoration are
inside the measured envelopes. The prepared total remains distinct
from an integrated physics step. Per-launch means, medians,
minima, maxima and nearest-rank p95s are stored in nanoseconds.
Each launch has too few samples for p99. Cross-process ranges are
separate from within-process tails.

| Workload | Actual points | Total median range (μs) | Total p95 range (μs) | Velocity median (μs) | Per point per sweep (ns) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Independent disks, warm 8 | 100 | 31.0–31.1 | 31.1–68.8 | 11.3 | 14.1 |
| Two-point chain, warm 8 | 100 | 37.2–37.4 | 37.6–74.5 | 20.1 | 25.1 |
| Independent disks, warm 8 | 1,000 | 376–385 | 390–484 | 111.9 | 14.0 |
| Two-point chain, warm 8 | 1,000 | 435–447 | 475–588 | 201.2 | 25.2 |
| Independent disks, warm 8 | 10,000 | 4,869–5,091 | 5,935–6,202 | 1,201 | 15.0 |
| Two-point chain, warm 8 | 10,000 | 5,109–5,446 | 5,549–6,815 | 2,088 | 26.1 |
| Two-point chain, warm 4 | 1,000 | 341–342 | 362–631 | 102.2 | 25.6 |
| One-point chain, warm 8 | 500 | 243–249 | 263–329 | 100.0 | 25.0 |
| Independent disks, cold 8 | 1,000 | 270–283 | 281–403 | 112.5 | 14.1 |
| Integrated 5-stack, two-point warm 8 | 10 | 7.9–8.2 | 8.0–8.2 | 1.85 | 23.1 |
| Integrated 5-stack, one-point warm 8 | 5 | 6.0–6.3 | 6.1–6.4 | 0.90 | 22.5 |

At 10k rows the order stage took 423 μs for pairs and 435 μs for
chains. Resolve, row preparation, cache match, cache application
and cache update medians were respectively 636, 151, 460, 105 and
557 μs for pairs and 494, 125, 590, 49 and 632 μs for chains.
Geometry accounted for 1,210 and 644 μs. These are medians of
process medians and do not sum exactly to the measured envelope
median. In the integrated 10-row case, reference discovery took
0.4 μs, geometry 0.6 μs, sorting and resolution 0.1 μs each,
position correction 3.0 μs, and end-pose cache update 1.0 μs.
These measurements favor keeping dense indices through the hot
sweeps and profiling preparation and cache work when integrating
larger worlds. One-point rows reduce this measured cost but lost
independent torque support in the corresponding stability tests.

| Case | Live/reserved bodies (bytes) | Live/reserved rows | Live/reserved cache | Live/reserved preparation |
| --- | ---: | ---: | ---: | ---: |
| 10k independent points | 3,520,000 / 3,520,000 | 3,040,000 / 3,040,000 | 1,760,000 / 3,520,000 | 2,640,000 / 3,600,000 |
| 10k chain points | 880,176 / 880,176 | 3,040,000 / 3,040,000 | 1,760,000 / 3,520,000 | 1,720,016 / 1,720,016 |
| Integrated 5-stack | 1,056 / 1,056 | 3,040 / 3,040 | 1,760 / 3,520 | 2,712 / 2,760 |

The retained cache includes both alternating storage vectors. Capacity
observations captured growth in initial prepared trials and zero
capacity growth in 792 measured trials. This observes the tracked
containers and does not measure total allocations or process memory.
Prepared input templates and pair arrays are external to the timed
solver and listed separately here for scale. For 10k independent
points those use 3,520,000 body bytes and 160,000 pair-index bytes.
For 10k chain points the corresponding values are 880,176 and 80,000
bytes. The diagnostic observers, allocator overhead and program
runtime storage are outside the tracked vectors.

## Proposed 009B contract, pending approval

Use one authoritative physics world, centered single-shape bodies
initially, and full stable generational identities at the ownership
boundary. Keep collider identity, shape revision and body ownership
explicit so a later collider offset cannot accidentally become a
center-of-mass lever arm. Apply validated commands at fixed-tick
boundaries and stage or reject invalid mutations before publication.
During preparation and solving, the world holds exclusive body access
and pins the meaning of its resolved dense indices. Invalidate
the cache through lifecycle, changed shape, motion, material, kind or
mass properties, and match remaining features with documented anchors
and normal continuity.

Begin verification at **60 Hz, eight velocity sweeps, two scalar
points where geometry supplies them, warm starting, and three bounded
position sweeps**. The preregistered numerical settings are a
1 m/s restitution threshold, 2 mm slop and correction strength
0.25 with per-point bounds. Default restitution 0 and friction 0.6
are useful initial fixture settings. Preserve stable global pair and
feature order independent of broad-phase traversal. Geometry errors
must propagate and sensors must remain separate from impulse rows.
Complete the pose/cache refresh and only then publish snapshots
and events. A production contract must define whether a numerical step
error rejects a staging buffer or poisons the simulation while retaining
the last published snapshot. The research implementation uses the
second policy and reports failure.

Carry forward the 009A.2D tree proposal, contingent on owner acceptance.
Use the spatial median build for staged initial scenes with 0.10 m
absolute and 0.05 relative fat padding as evaluated. Keep brute force
as the independent correctness oracle. Incremental insertion from an
empty world, streaming, retained memory, startup cost and tree spatial
drift remain integration questions. Revalidate broad phase plus
canonical solver ordering with measured preparation and step budgets.

This baseline passes the stated ordinary flat resting and aligned
2/5/10-stack targets. It does not support an unconditional stacking
promise. The 20-stack collapsed at sixteen sweeps, the aligned 100:1
case required the higher budget to retain its layers, and the mixed
holdout remained active. Eight sweeps are a starting configuration.
Owner approval should define production limits and representative
acceptance fixtures. If tall stacks or heavier mass ratios matter,
a bounded comparison of the two scalar normals against a coupled
two-point normal solve has concrete motivation. If position pass cost,
rate sensitivity or near-touch cache loss matters, investigate those
independently with matched scenes and completed-step contracts.

## Reproduction and raw evidence

From the root on the desktop, the following commands examine the
existing sealed archive. Reuse the same paths and exact hashes while
resuming. The ordered phases are `analytical`, `stability`,
`confirmation`, and `performance`. Each terminal ID is retained.

```powershell
New-Item -ItemType Directory -Force target/009a3 | Out-Null
if (!(Test-Path -LiteralPath target/009a3/solver.exe)) {
    Copy-Item -LiteralPath evidence/009a3/solver.exe -Destination target/009a3/solver.exe
}
powershell -NoProfile -ExecutionPolicy Bypass -File investigations/physics-solver/measure.ps1 -Action run -Phase performance
python -B investigations/physics-solver/summarize.py evidence/009a3
powershell -NoProfile -ExecutionPolicy Bypass -File evidence/009a3/validate.ps1
```

For a fresh reproduction, build with `rustc --edition 2024 -C opt-level=3
-D warnings investigations/physics-solver/main.rs -o <new-executable>`.
Create a separate evidence folder with copies of `contract-a.md` and
`protected-sha256.txt`, pass `-Evidence` and `-Executable`, run
`-Action freeze`, then the four ordered phases. To run one observation
independently, use the standalone commands below. Save stdout and
stderr and record the host for comparisons.

```powershell
& target/009a3/solver.exe analytical
& target/009a3/solver.exe simulate stack5 warm8 60 30 1729
& target/009a3/solver.exe simulate mixed-holdout warm8 60 12 20813
& target/009a3/solver.exe performance chain 10000 warm8
& target/009a3/solver.exe --help
```

Evidence lives under `evidence/009a3/`. The manifest and its seal,
the release executable, environment files, `raw/`, `attempts/` and
phase checkpoints are the original observations. The attempt ledger
preserves every invocation and rejection. `stability.csv`,
`convergence.csv`, `stability-memory.csv`, `bounce-impacts.csv` and
`analytical.csv` contain data derived from the step and residual
series. `performance-samples.csv`, `performance-summary.csv` and
`performance-memory.csv` retain timings and storage estimates by
process and trial. `failures.csv` lists the intentional invalid inputs.
The completed but physically unstable scenarios remain visible in
`stability.csv`. `determinism.csv` records the replay audit. Numeric
timings are integer nanoseconds in raw files. Derived ratios and means
retain the precision of their Python calculations. The raw storage
cap is 128 MiB, separate from the Cargo build directory.

### Final validation

Formatting, strict Clippy, locked offline workspace checks, tests and
doctests, engine release tests and doctests, and the workspace release
build passed. Workspace tests had 280 passed and 6 ignored. Engine release
tests had 164 passed and 4 ignored. Optimized standalone tests passed for
the solver (17), broad phase (39), geometry (13), and feasibility (12).
The two numerical audits reconciled raw status and records, checked
analytical tolerances and recomputed stored stability and performance
statistics. Checks matched all 117 protected files to the starting
hashes and verified the prior broad-phase seal's sources, allowing Git
line-ending normalization for that historical comparison. H001 verified
16,875 files, 3,864 directories and 459,296,312 preserved bytes.
Tracked and new-file whitespace checks passed. The production
engine, dependencies and previous research implementation were
outside the changed paths.
