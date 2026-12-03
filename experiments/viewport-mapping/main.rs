#[allow(dead_code, reason = "the isolated harness omits production drawing")]
mod transform;
pub mod viewport;

pub use transform::{Camera2d, Transform2d};

#[cfg(not(test))]
fn measure(repeat: usize, batch: usize, name: &str, mut operation: impl FnMut(usize)) {
    const OPERATIONS: usize = 8192;
    let start = std::time::Instant::now();
    for i in 0..OPERATIONS {
        operation(i + batch);
    }
    let elapsed = start.elapsed().as_nanos();
    if batch != 0 {
        println!("{repeat},{name},{batch},{OPERATIONS},{elapsed}");
    }
}

#[cfg(not(test))]
fn main() {
    use std::hint::black_box;
    use viewport::{PhysicalPoint, PhysicalRect, ViewportMapping, Visibility2d, WindowMetrics};

    const BATCHES: usize = 51;
    let fixtures: [_; 64] = std::array::from_fn(|i| {
        let panel = PhysicalRect {
            origin: [7, 11],
            size: [800 + i as u32 * 11, 600 + i as u32 * 5],
        };
        let metrics = WindowMetrics::new(
            [panel.size[0] + 20, panel.size[1] + 30],
            [1.0, 1.25, 1.5, 1.75, 2.0][i % 5],
        )
        .unwrap();
        let visibility = match i % 3 {
            0 => Visibility2d::LegacyLogical,
            1 => Visibility2d::Fit {
                reference: [800.0, 600.0],
            },
            _ => Visibility2d::FixedHeight { height: 600.0 },
        };
        let world = [i as f64 - 40.0, 20.0 - i as f64];
        let camera = Camera2d::new(world, i as f64 * 0.04, 0.8 + i as f64 * 0.03).unwrap();
        let view = ViewportMapping::new(metrics, panel, visibility, camera).unwrap();
        let point = view
            .world_to_physical([world[0] + 12.0, world[1] - 9.0])
            .unwrap();
        let lookup = match i % 8 {
            0 => PhysicalPoint([-1.0, 2.0]),
            1 => PhysicalPoint([8.0, 12.0]),
            _ => point,
        };
        (metrics, panel, visibility, camera, view, world, lookup)
    });

    println!("repeat,stage,batch,operations,elapsed_ns");
    for repeat in 0..3 {
        for batch in 0..=BATCHES {
            measure(repeat, batch, "construct", |i| {
                let (metrics, panel, policy, camera, ..) = black_box(fixtures[i % fixtures.len()]);
                black_box(ViewportMapping::new(metrics, panel, policy, camera).unwrap());
            });
            measure(repeat, batch, "project", |i| {
                let (_, _, _, _, view, world, _) = black_box(fixtures[i % fixtures.len()]);
                black_box(view.world_to_physical(world));
            });
            measure(repeat, batch, "pick", |i| {
                let (_, _, _, _, view, _, point) = black_box(fixtures[i % fixtures.len()]);
                black_box(view.pick(point));
            });
        }
    }
}
