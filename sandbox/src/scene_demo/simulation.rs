use std::time::Duration;

use gamorama5000_engine::ecs::Read;

use super::components::{Enemy, MoveSpeed, POSITION_LIMIT, Position, Target};
use super::state::{DemoResult, SceneDemo};

pub(super) fn advance(
    demo: &mut SceneDemo,
    direction: [f32; 2],
    delta: Duration,
) -> DemoResult<()> {
    if demo.paused {
        return Ok(());
    }
    let active = &mut demo.accepted.active;
    let world = active.instance.world_mut();
    let dt = delta.as_secs_f32();
    let length = direction[0].hypot(direction[1]);
    if length > 0.0
        && let Ok(Some(speed)) = world.get::<MoveSpeed>(active.player)
    {
        let distance = speed.0 * dt;
        if let Ok(Some(position)) = world.get_mut::<Position>(active.player) {
            let [x, y] = position.0;
            let [max_x, max_y] = POSITION_LIMIT;
            position.0 = [
                (x + direction[0] / length * distance).clamp(-max_x, max_x),
                (y + direction[1] / length * distance).clamp(-max_y, max_y),
            ];
        }
    }

    // Sample every target from the same read-only snapshot. Commit movements
    // after the query so enemies can target other enemies in any row order.
    active.enemy_moves.clear();
    world.for_each_read::<(Read<Enemy>, Read<Position>, Read<MoveSpeed>, Read<Target>), _>(
        |entity, (_, position, speed, target)| {
            let Ok(Some(destination)) = world.get::<Position>(target.0) else {
                return;
            };
            let offset = [
                destination.0[0] - position.0[0],
                destination.0[1] - position.0[1],
            ];
            let length = offset[0].hypot(offset[1]);
            if length > 0.0 {
                let fraction = (speed.0 * dt / length).min(1.0);
                active.enemy_moves.push((
                    entity,
                    Position([
                        position.0[0] + offset[0] * fraction,
                        position.0[1] + offset[1] * fraction,
                    ]),
                ));
            }
        },
    )?;
    for &(entity, next) in &active.enemy_moves {
        if let Some(position) = world.get_mut::<Position>(entity)? {
            *position = next;
        }
    }
    Ok(())
}
