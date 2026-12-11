# Physics material policies and impulses

## Restitution

Each collider supplies a restitution coefficient in `0..=1` and a
friction coefficient in `0..=4`. The physics world chooses one
restitution rule for every solid contact.

| `RestitutionCombine2d` | Effective restitution for coefficients `a` and `b` |
| --- | --- |
| `Maximum` (default) | `max(a, b)` |
| `Minimum` | `min(a, b)` |
| `Average` | `(a + b) / 2` |
| `Multiply` | `a * b` |

```rust
use gamorama5000_engine::physics::{PhysicsWorld2d, RestitutionCombine2d};

let mut world = PhysicsWorld2d::new()?;
world.set_restitution_combine(RestitutionCombine2d::Minimum);
assert_eq!(world.restitution_combine(), RestitutionCombine2d::Minimum);
# Ok::<(), gamorama5000_engine::physics::PhysicsError>(())
```

Call `PhysicsRuntime2d::set_restitution_combine` when using the runtime.
The next step uses the selected rule. The enum accepts only supported
rules, and collider attachment and editing continue to validate both
coefficients. Every formula is symmetric. A world supplies one rule,
so contacts have no policy conflicts or body-order priority.

A change clears the warm-start cache, including the evidence used by
support-conditioned restitution. Setting the current rule preserves
that history. Sensor behavior and contact event identity are unchanged.
Restitution applies at closing speeds strictly above 1 m/s, subject to
the existing support rule for eligible two-point contacts. Friction
continues to use `sqrt(a * b)` with the colliders' friction coefficients,
so a frictionless collider produces zero effective friction.
[Solver behavior](PHYSICS_SIMULATION.md)

Existing Rust callers and authored scenes require no migration. A new
world starts with Maximum. The version 1 scene codec still stores
body and collider descriptors. Apply the policy in application code
when creating or replacing a runtime from scene data. If game settings,
saves or replay inputs include the policy, the application owns their
serialization and applies ordered changes at the same tick boundaries
during playback. [Scene codec](PHYSICS_SCENES.md)

## Instantaneous impulses

| Method on `PhysicsWorld2d` or `TickInputs` | Effect |
| --- | --- |
| `apply_impulse(body, j)` | Adds `j / mass` to linear velocity through the center of mass. |
| `apply_impulse_at_point(body, j, point)` | Adds `j / mass` to linear velocity and the 2D cross product `(point - center) × j / inertia` to angular velocity. |
| `apply_angular_impulse(body, l)` | Adds `l / inertia` to angular velocity. |

Linear impulse `j` is in world-space N·s (kg·m/s). The application
point is an absolute world-space position in meters, with Y up. Each
coordinate must be within ±100,000 m. Positive angular impulse `l`
in N·m·s (kg·m²/s) increases counterclockwise angular velocity in rad/s.
An attached circle or box supplies the centered inertia. A bare body
uses its configured bare inertia.

```rust
use std::time::Duration;

// runtime owns body, a dynamic handle resolved by the game.
let fire = true;
runtime.update(Duration::from_millis(17), false, |inputs| {
    if fire && inputs.completed_ticks() == 0 {
        let [x, y] = inputs.body(body)?.pose.position;
        inputs.apply_impulse_at_point(body, [2.0, 0.0], [x, y - 0.3])?;
    }
    Ok(())
})?;
```

The update callback runs before each admitted tick. Consume a one-shot
game input once when multiple ticks are admitted. Use `runtime.inputs()`
for an immediate edit outside the callback, or call the world methods
directly if you own the world. A successful edit is immediately visible
in the authoritative velocity. The next successful step advances the
pose and publishes the runtime presentation pose. An impulse leaves the
stored force and torque intact. Use `set_force` for sustained force
integrated over time.

A changed velocity advances the motion revision, which makes the prior
warm-start entries for that body ineligible. A zero or rounded-away
impulse leaves state and revision intact. Dynamic bodies always
participate in simulation, including bodies at rest. The engine has no
sleeping or wake-up state.

Static and kinematic bodies return `BodyKindMismatch`. Foreign and
stale handles return `ForeignWorld` and `StaleIdentity`. Nonfinite
impulses, out-of-range points, and resulting velocity components
outside ±10,000 m/s or angular velocity outside ±10,000 rad/s return
`InvalidNumber` without clamping. An exhausted motion revision returns
`RevisionExhausted`. A rejected impulse leaves state intact. Like other
tick inputs, a successful impulse before an unsuccessful step remains
applied. Step rollback starts from the post-input state.
[Fixed-step inputs](PHYSICS_INTEGRATION.md)

## Native sandbox

```powershell
cargo run --offline --locked --release -p gamorama5000-sandbox --features text -- --physics-materials
```

- Press **Space** to launch identical 4 m/s impacts across all four panels.
  The labels show the outgoing normal velocities from the engine.
- Press **Up / Down** to adjust marble restitution and **Left / Right** to
  adjust peg restitution in increments of 0.05. **1–4** set the peg to
  0, 0.4, 0.86 and 1. Press **Space** to run with the new values.
- Press **C** for a center impulse. The 1 kg box reaches 2 m/s and the
  3 kg box reaches approximately 0.67 m/s. Both angular velocities stay zero.
- Press **O** for the same impulse at a point 0.30 m below center. The
  linear readings stay the same, and both boxes rotate counterclockwise.
  The lighter box's angular speed is three times the heavier box's.
- Press **T** for an angular-only impulse. Both boxes rotate in place.
  **R** restores the initial values. Use the window close control to exit.

Trials freeze after a short fixed number of ticks so their outcomes can
be inspected. The engine provides the motion and the readouts throughout.
[Native captures, regression results and benchmarks](PHYSICS_MATERIALS_VERIFICATION.md)
