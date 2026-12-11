# Continuous collision detection

CCD is an opt-in fixed-step feature for dynamic bodies whose travel
can skip obstacles. The other body can be static, kinematic or
dynamic. Existing worlds start with discrete collision detection.

## Public API

Call `set_body_ccd(BodyId, bool) -> Result<(), PhysicsError>` on the
world or runtime. Only a live dynamic body may opt in. A body can be
configured before attaching a collider. Detachment keeps the opt-in
and body destruction removes it. If both endpoints opt in, their
pair is considered once. Dynamic bodies in a solved impact island
also participate for the rest of that tick. This lets a fast body
transfer motion through unflagged partners.

`CcdConfig2d` controls the world-wide work limits independently of
activation. `minimum_travel` is the minimum relative displacement in
meters over the remaining interval, in `0..=1000`, with default zero.
`max_advances` is the number of accepted impact batches allowed per
tick, in `1..=32`, with default 16.

~~~rust
use gamorama5000_engine::physics::{BodyId, PhysicsError, PhysicsWorld2d};
use gamorama5000_engine::physics::ccd::CcdConfig2d;

fn launch(world: &mut PhysicsWorld2d, body: BodyId) -> Result<(), PhysicsError> {
    let mut limits = CcdConfig2d::default();
    limits.max_advances = 12;
    world.set_ccd_config(limits)?;
    world.set_body_ccd(body, true)?;
    world.apply_impulse(body, [32.0, 0.0])?;
    world.step()?;
    for batch in world.ccd_impact_batches() {
        for impact in batch.impacts {
            println!("tick {} at {:.4}: {:?}", batch.tick, impact.fraction, impact.bodies);
        }
    }
    Ok(())
}
~~~

Use `body_ccd_enabled` to read a body's explicit setting. Descriptors
and serialized scenes remain compatible. Opt bodies in through
application code after scene loading, and replay ordered settings
and impulses at the same tick boundaries.

## Capability matrix

| Translating shape | Circle partner | Fixed-orientation box partner |
| --- | --- | --- |
| Circle | Analytical ray against the sum of radii | Analytical translation against a rounded rectangle |
| Fixed-orientation box | Equivalent relative sweep in box space | Overlap intervals along four separating axes |

Both centers can translate. The cast displacement is
`(vA - vB) * remaining`. Circles can spin because spin leaves their
geometry fixed. A box can start at any admitted angle. A box with
nonzero angular velocity takes the rotating-pair fallback. Its swept
bounds use the circumscribed disk to count eligible potential pairs.
Actual response for these pairs remains discrete, with the exclusion
count exposed as `CcdStats::rotating_candidates`. This includes spin
acquired after an impact. Rotating paddles and pure angular flicks
can still tunnel.

Sensors retain discrete enter and exit observations, including their
ability to miss a fast pass between ticks. Candidate filtering uses
the same reciprocal category and mask rules as discrete pairs.
Initial overlap and touching are handled by the initial solver or by
an impact's touching contact network. Pure grazing with no approaching
physical contact applies no continuous impulse.

## Integration and rollback

Apply tick inputs, gravity, force and torque once. Run the ordinary
contact and warm-started velocity solve, including support-conditioned
restitution. On an opted-in tick, advance poses to the earliest
analytical entry and solve there. All bodies share the same clock.
Candidate searches reuse static leaves from the production tree and
build independent swept bounds for moving bodies. Rebuild trajectories
after every accepted impact. When the sweep finds no further impact,
advance through the remaining interval.

The TOI solve uses the production manifold generator and velocity
constraints, including configured restitution mixing and geometric-mean
friction. The existing closing-speed threshold is 1 m/s. Touching
neighbors participate through dynamic bodies and use zero restitution
target. These impact iterations start cold. After advancement, the
original position solve and cache refresh run once. Cache entries
incident to an affected dynamic body are dropped.

TOIs within 1e-12 seconds of the earliest entry form one batch and are
solved in canonical pair order. A distinct rank is assigned to each
batch within the tick. If roundoff prevents construction of a manifold
at the analytical pose, a geometry-only skin of 4e-8 m per shape can
recover the witnesses. The reported `recovered_geometry` flag marks
this approximation. Poses and time remain at the analytical advance.
Candidate entries closing at 1e-8 m/s or less are ignored.

The fixed tick has bounds of 2,000,000 tree visits, 1,000,000 leaf
examinations, 131,072 swept candidates, 131,072 island geometry checks
and 2,000,000 impact velocity operations. Publication allows up to
32,768 impacts in a window of 32 batches. Exhausted work or unresolved
geometry and numeric errors reject the tick. Poses, velocities,
tick index and prior observation windows are preserved. Successful
inputs before the failed step remain in effect. There is no partial
advance through an unresolved supported collision.

## Observations and profiling

Use `ccd_impact_batches()` and the runtime's
`UpdateReport::ccd_impact_batches` to read newly delivered impacts.
A record contains fraction of the original tick, batch order,
canonical body and collider handles, impact poses, surface witnesses
in meters, A-to-B normal, incoming point velocities in m/s, mixed
coefficients and final normal and tangent impulses in N·s. A single
record can describe a transient collision that completes before the
next ordinary observation. Legacy events and detailed contact batches
keep their original pre-integration sampling cadence.

`StepReport::ccd` provides work counts and reserved scratch and
observation bytes. With `profiling`, `StepTimings::ccd` separates
swept preparation, tree search, TOI calculation, advancement and
resolution. These timings are components of pose integration.
Public geometry queries remain independently available for read-only
projection and placement checks.

## Native sandbox

~~~powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-ccd
~~~

- Select **1–9** for thin wall, small peg, head-on disks, translating
  target, repeated rebounds, stack, graze, box impact and rotation.
- Press **N** once to compare final positions and impact fractions.
  In the rebounds preset, check three continuous hits in one tick.
  In rotation, check the rotating-candidate exclusion.
- Use **Up / Down** for speed, **F** for rate, **A / D** for obstacle
  size, and **Q / E** for restitution. **C** toggles CCD on the right.
- Use **P** for slow playback, **N** for a paused step, and **R** to
  reset the configured trial. Close using the window control.

[Architecture comparison](PHYSICS_CCD_RESEARCH.md) ·
[Verification results and measurements](PHYSICS_CCD_VERIFICATION.md)
