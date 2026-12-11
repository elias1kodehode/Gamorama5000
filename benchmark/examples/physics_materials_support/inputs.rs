use std::error::Error;

use gamorama5000_engine::physics::{BodyId, PhysicsWorld2d, RestitutionCombine2d};

pub fn configure(world: &mut PhysicsWorld2d, mode: &str) -> Result<(), Box<dyn Error>> {
    let rule = match mode {
        "default" | "impulse" | "point" => return Ok(()),
        "minimum" => RestitutionCombine2d::Minimum,
        "average" => RestitutionCombine2d::Average,
        "multiply" => RestitutionCombine2d::Multiply,
        _ => return Err("unknown policy or impulse mode".into()),
    };
    world.set_restitution_combine(rule);
    Ok(())
}

pub fn apply(
    world: &mut PhysicsWorld2d,
    ids: &[BodyId],
    mode: &str,
    j: f64,
) -> Result<(), Box<dyn Error>> {
    match mode {
        "impulse" => {
            for &id in ids {
                world.apply_impulse(id, [j, 0.0])?;
            }
        }
        "point" => {
            for &id in ids {
                let [x, y] = world.body(id)?.pose.position;
                world.apply_impulse_at_point(id, [j, 0.0], [x, y - 0.5])?;
            }
        }
        _ => {}
    }
    Ok(())
}
