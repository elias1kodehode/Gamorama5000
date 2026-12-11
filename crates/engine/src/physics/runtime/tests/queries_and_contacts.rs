use super::*;
use crate::physics::query::{GeometryFilter2d, GeometryQuery2d, QueryMode2d};

#[test]
fn repeated_queries_and_detailed_contact_delivery_preserve_runtime_replay() {
    fn replay(observe: bool) -> Vec<([u64; 6], Vec<crate::physics::events::ContactTransition>)> {
        let mut r = runtime([0.0, -9.81]);
        r.set_contact_tracking(true);
        r.set_detailed_contact_tracking(observe);
        r.set_restitution_combine(RestitutionCombine2d::Average);
        let mut disk = ColliderDesc2d::new(Shape2d::Circle { radius: 0.4 });
        disk.material.restitution = 0.86;
        let (_, ball) = r
            .spawn_bound(desc([0.0, 2.0], dynamic()), Some(disk))
            .unwrap();
        let floor = ColliderDesc2d::new(Shape2d::Box {
            half_extents: [8.0, 0.5],
        });
        r.spawn_bound(desc([0.0, -0.5], BodyMode2d::Static), Some(floor))
            .unwrap();
        let mut seen = Vec::new();
        for frame in 0..210 {
            let query = GeometryQuery2d::Cast {
                pose: Pose2d {
                    position: [0.0, 4.0],
                    angle: 0.33,
                },
                shape: Shape2d::Box {
                    half_extents: [0.5, 0.2],
                },
                translation: [0.0, -7.0],
                mode: QueryMode2d::All,
            };
            if observe {
                let _ = r
                    .query_geometry(query, GeometryFilter2d::default())
                    .unwrap();
            }
            let update = r
                .update(ms(50), false, |inputs| {
                    if observe {
                        let _ = inputs.query_geometry(query, GeometryFilter2d::default())?;
                    }
                    if inputs.completed_ticks() == 120 {
                        inputs.apply_impulse_at_point(ball, [0.6, 2.0], [0.25, 0.25])?;
                    }
                    Ok(())
                })
                .unwrap();
            assert!(update.failure.is_none());
            assert_eq!(update.detailed_contact_batches, if observe { 3 } else { 0 });
            if observe {
                assert_eq!(
                    r.detailed_contact_batches()
                        .map(|batch| batch.tick)
                        .collect::<Vec<_>>(),
                    [3 * frame + 1, 3 * frame + 2, 3 * frame + 3]
                );
            }
            let body = r.physics().body(ball).unwrap();
            let state = [
                body.pose.position[0],
                body.pose.position[1],
                body.pose.angle,
                body.velocity.linear[0],
                body.velocity.linear[1],
                body.velocity.angular,
            ]
            .map(f64::to_bits);
            let transitions = r
                .contact_batches()
                .flat_map(|batch| batch.events.iter().map(|event| event.transition))
                .collect();
            seen.push((state, transitions));
        }
        let last_tick = r.physics().completed_ticks();
        let no_ticks = r.update(Duration::ZERO, false, |_| Ok(())).unwrap();
        assert_eq!(no_ticks.detailed_contact_batches, 0);
        if observe {
            assert_eq!(r.detailed_contact_batches().last().unwrap().tick, last_tick);
        }
        seen
    }
    assert_eq!(replay(false), replay(true));
}
