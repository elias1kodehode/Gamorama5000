use std::hint::black_box;

use crate::Color;
use crate::presentation::{PresentationConfig, PresentationFrame};

use super::*;

const WARM_UP: usize = 12;
const SAMPLES: usize = 60;
const SEED: u64 = 0x011f_5000;

fn objects(count: usize) -> Vec<BodyDesc2d> {
    let mut seed = SEED;
    (0..count)
        .map(|index| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let rate = f64::from((seed >> 40) as u32) / 16_777_216.0;
            desc(
                [
                    f64::from((index % 100) as u32),
                    f64::from((index / 100) as u32),
                ],
                BodyMode2d::Kinematic {
                    velocity: Velocity2d {
                        linear: [2.0 + rate, -1.0],
                        angular: 0.2 + rate,
                    },
                },
            )
        })
        .collect()
}

#[test]
#[ignore = "focused release-only pose capture, sampling and draw command timings"]
fn optimized_pose_history_cost() {
    println!(
        "configuration,seed={SEED},warmup={WARM_UP},samples={SAMPLES},one_tick_per_sample,solver_hz=60,no_colliders"
    );
    println!(
        "sample,bindings,history,iteration,update_ns,history_ns,sampler_ns,legacy_access_ns,draw_commands_ns"
    );
    for count in [100, 1_000, 10_000] {
        let descriptors = objects(count);
        for history in [false, true] {
            let mut runtime = runtime([0.0; 2]);
            runtime.reserve_bindings(count).unwrap();
            let mut entities = Vec::with_capacity(count);
            for &descriptor in &descriptors {
                entities.push(runtime.spawn_bound(descriptor, None).unwrap().0);
            }
            let phase = Instant::now();
            runtime.set_pose_history_enabled(history).unwrap();
            let activation = phase.elapsed();
            let mode = if history {
                PoseSampling2d::Interpolated
            } else {
                PoseSampling2d::Latest
            };
            let mut frame = PresentationFrame::new(PresentationConfig::default());
            let mut poses = Vec::with_capacity(count);
            let history_stats = runtime.pose_history_stats();
            for iteration in 0..WARM_UP + SAMPLES {
                let (report, timings) = runtime
                    .update_profiled(Duration::from_nanos(16_666_667), false, |_| Ok(()))
                    .unwrap();
                assert_eq!(report.schedule.completed, 1);
                poses.clear();
                let phase = Instant::now();
                let sampler = runtime.presentation_sampler(mode);
                for &entity in &entities {
                    poses.push(sampler.pose(black_box(entity)).unwrap());
                }
                let sampling = phase.elapsed();
                let phase = Instant::now();
                for &entity in &entities {
                    black_box(runtime.presentation(black_box(entity)).unwrap());
                }
                let ecs_access = phase.elapsed();
                let phase = Instant::now();
                let mut draw = frame.start_redraw(None);
                let mut world = draw.world();
                for &pose in &poses {
                    world.set_transform(pose.transform());
                    world.fill_rectangle(-4.0, -4.0, 8.0, 8.0, Color::WHITE);
                }
                black_box(frame.world.command_count());
                let draw_prep = phase.elapsed();
                if iteration >= WARM_UP {
                    println!(
                        "sample,{count},{history},{iteration},{},{},{},{},{}",
                        timings.total.as_nanos(),
                        timings.pose_history.as_nanos(),
                        sampling.as_nanos(),
                        ecs_access.as_nanos(),
                        draw_prep.as_nanos()
                    );
                }
            }
            // Measure removal and reuse separately from capture and sampling.
            let mut entity = entities[entities.len() / 2];
            let phase = Instant::now();
            for _ in 0..100 {
                runtime.despawn(entity).unwrap();
                entity = runtime
                    .spawn_bound(descriptors[descriptors.len() / 2], None)
                    .unwrap()
                    .0;
            }
            let lifecycle = phase.elapsed();
            let final_stats = runtime.pose_history_stats();
            assert_eq!(final_stats.row_capacity, history_stats.row_capacity);
            assert_eq!(
                final_stats.captures,
                if history {
                    (WARM_UP + SAMPLES) as u64 * count as u64
                } else {
                    0
                }
            );
            println!(
                "storage,{count},{history},{},{},{},{},{},{}",
                final_stats.live_rows,
                final_stats.row_capacity,
                final_stats.live_payload_bytes,
                final_stats.reserved_payload_bytes,
                activation.as_nanos(),
                lifecycle.as_nanos()
            );
        }
    }
}
