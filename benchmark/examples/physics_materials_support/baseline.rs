use std::error::Error;

use gamorama5000_engine::physics::{BodyId, PhysicsWorld2d};

pub fn configure(_: &mut PhysicsWorld2d, mode: &str) -> Result<(), Box<dyn Error>> {
    match mode {
        "default" | "impulse" | "point" => Ok(()),
        _ => Err("policy requires the candidate engine".into()),
    }
}

pub fn apply(world: &mut PhysicsWorld2d, ids: &[BodyId], mode: &str, j: f64) -> Result<(), Box<dyn Error>> {
    if matches!(mode, "impulse" | "point") {
        for &id in ids {
            let state = world.body(id)?;
            let mut velocity = state.velocity;
            velocity.linear[0] += j * state.inverse_mass();
            if mode == "point" {
                let y = state.pose.position[1];
                let arm_y = (y - 0.5) - y;
                velocity.angular += (-arm_y * j) * state.inverse_inertia();
            }
            world.set_velocity(id, velocity)?;
        }
    }
    Ok(())
}
