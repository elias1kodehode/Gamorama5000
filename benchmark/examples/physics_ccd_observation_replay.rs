//! Identical workload for the pre-CCD and current executables.

use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};
use gamorama5000_engine::physics::{
    BodyDesc2d, BodyMode2d, ColliderDesc2d, MassProperties2d, PhysicsError, PhysicsWorld2d, Pose2d,
    Shape2d, Velocity2d,
};

fn main() -> Result<(), PhysicsError> {
    let mut world = PhysicsWorld2d::new()?;
    world.set_contact_tracking(true);
    world.set_detailed_contact_tracking(true);
    let mut spawn = |position, mode, shape: Shape2d| {
        let id = world.create_body(BodyDesc2d {
            pose: Pose2d {
                position,
                angle: 0.0,
            },
            mode,
        })?;
        let mut desc = ColliderDesc2d::new(shape);
        desc.material.restitution = 0.45;
        world.attach_collider(id, desc)?;
        Ok::<_, PhysicsError>(id)
    };
    spawn(
        [0.0, -0.5],
        BodyMode2d::Static,
        Shape2d::Box {
            half_extents: [25.0, 0.5],
        },
    )?;
    spawn(
        [2.0, 1.0],
        BodyMode2d::Kinematic {
            velocity: Velocity2d {
                linear: [-0.22, 0.0],
                angular: 0.0,
            },
        },
        Shape2d::Box {
            half_extents: [0.9, 0.18],
        },
    )?;
    let disk = spawn(
        [0.0, 4.0],
        BodyMode2d::Dynamic {
            velocity: Velocity2d::default(),
            mass: MassProperties2d {
                mass: 1.0,
                bare_inertia: 1.0,
            },
        },
        Shape2d::Circle { radius: 0.32 },
    )?;
    let mut hash = 0xcbf29ce484222325u64;
    for t in 0..600 {
        if t == 200 {
            world.apply_impulse_at_point(disk, [0.5, 3.0], [0.23, 0.34])?;
        }
        let cast = GeometryQuery2d::Cast {
            pose: Pose2d {
                position: [0.0, 8.0],
                angle: 0.24,
            },
            shape: Shape2d::Box {
                half_extents: [0.6, 0.2],
            },
            translation: [0.0, -9.0],
            mode: QueryMode2d::All,
        };
        let mut mix = |v: u64| hash = (hash ^ v).wrapping_mul(0x100000001b3);
        for hit in world
            .query_geometry(cast, GeometryFilter2d::default())?
            .hits
        {
            let hit = hit.impact.unwrap();
            mix(hit.fraction.to_bits());
            mix(u64::from(hit.initial_overlap));
        }
        world.step()?;
        for (_, state) in world.bodies() {
            for value in state
                .pose
                .position
                .into_iter()
                .chain([state.pose.angle])
                .chain(state.velocity.linear)
                .chain([state.velocity.angular])
            {
                mix(value.to_bits());
            }
        }
        let batch = world.detailed_contact_batches().last().unwrap();
        mix(batch.contacts.len() as u64);
        mix(batch.ended.len() as u64);
        for contact in batch.contacts {
            for point in contact.manifold.points() {
                mix(point.separation.to_bits());
            }
            for point in contact.point_motion() {
                mix(point.normal_speed.to_bits());
                mix(point.tangent_speed.to_bits());
                if let Some(impulse) = point.solved_impulse {
                    mix(impulse.normal.to_bits());
                    mix(impulse.tangent.to_bits());
                }
            }
        }
        for batch in world.contact_batches() {
            for event in batch.events {
                mix(match event.transition {
                    ContactTransition::PhysicalBegin => 1,
                    ContactTransition::PhysicalEnd => 2,
                    ContactTransition::SensorEnter => 3,
                    ContactTransition::SensorExit => 4,
                });
            }
        }
        println!("{},{hash:016x}", world.completed_ticks());
    }
    Ok(())
}
