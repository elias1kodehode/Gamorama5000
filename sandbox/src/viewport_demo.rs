use gamorama5000_engine::presentation::PresentationConfig;
use gamorama5000_engine::viewport::{Pick2d, Visibility2d};
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, Key, MouseButton, TextureFilter, WindowConfig,
    run_presented_with_textures,
};

pub(crate) fn run(
    mut window: WindowConfig,
    validation_sequence: bool,
) -> Result<(), ApplicationError> {
    window.title = "Gamorama5000 Viewport Demo".into();
    let fit = Visibility2d::Fit {
        reference: [800.0, 600.0],
    };
    let mut policy = fit;
    let mut center = [400.0, 300.0];
    let mut angle = 0.0;
    let mut zoom: f64 = 1.0;
    let mut announced = None;
    let mut sequence_tick = 0;
    let mut placed_marker = None;
    let settings = PresentationConfig {
        visibility: fit,
        camera: Camera2d::new(center, angle, zoom).unwrap(),
        ..Default::default()
    };
    println!("1 fit, 2 fixed height, 3 legacy logical, arrows pan, Q/E rotate, Z/X zoom, R reset.");
    println!(
        "Blue cross: current world point. Left click places a gold ring. Neutral square: overlay cursor."
    );
    run_presented_with_textures(
        window,
        settings,
        |registry| {
            registry.create_rgba8(
                [2, 2],
                &[
                    29, 130, 220, 255, 242, 184, 41, 255, 242, 184, 41, 255, 29, 130, 220, 255,
                ],
                TextureFilter::Nearest,
            )
        },
        |texture, delta, input, frame| {
            for (key, value) in [
                (Key::Digit1, fit),
                (Key::Digit2, Visibility2d::FixedHeight { height: 600.0 }),
                (Key::Digit3, Visibility2d::LegacyLogical),
            ] {
                if input.is_key_pressed(key) {
                    policy = value;
                }
            }
            let axis = |positive, negative| {
                f64::from(
                    i32::from(input.is_key_down(positive)) - i32::from(input.is_key_down(negative)),
                )
            };
            let dt = delta.as_secs_f64();
            if input.is_key_pressed(Key::R) {
                center = [400.0, 300.0];
                angle = 0.0;
                zoom = 1.0;
            }
            center[0] += axis(Key::ArrowRight, Key::ArrowLeft) * dt * 230.0;
            center[1] += axis(Key::ArrowDown, Key::ArrowUp) * dt * 230.0;
            angle += axis(Key::E, Key::Q) * dt;
            zoom = (zoom * (axis(Key::X, Key::Z) * dt).exp()).clamp(0.25, 4.0);
            // The capture runner uses this one-shot sequence so operating
            // system focus rules cannot interfere with its reference frames.
            if validation_sequence
                && sequence_tick < 256
                && frame
                    .metrics()
                    .is_some_and(|m| m.physical_size() == [1281, 720])
            {
                sequence_tick += 1;
                match sequence_tick {
                    64 => {
                        policy = Visibility2d::FixedHeight { height: 600.0 };
                        println!("sequence,fixed-height");
                    }
                    128 => {
                        center = [475.0, 275.0];
                        angle = 0.31;
                        zoom = 1.35;
                        println!("sequence,camera-motion");
                    }
                    192 => {
                        policy = Visibility2d::LegacyLogical;
                        center = [400.0, 300.0];
                        angle = 0.0;
                        zoom = 1.0;
                        println!("sequence,legacy-policy");
                    }
                    256 => {
                        policy = fit;
                        println!("sequence,fit-restored");
                    }
                    _ => {}
                }
            }
            let camera = Camera2d::new(center, angle, zoom).unwrap();
            frame.set_view(policy, camera);

            let presented = frame.last_presented();
            if let Some(snapshot) = presented {
                let map = snapshot.mapping;
                let stamp = (
                    snapshot.identity.metrics_generation,
                    map.camera(),
                    map.reference_extent(),
                );
                if announced != Some(stamp) {
                    let metrics = map.metrics();
                    let rect = map.content();
                    let coverage = map.raster_coverage();
                    println!(
                        "present,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                        snapshot.identity.metrics_generation.0,
                        snapshot.identity.frame_id.0,
                        metrics.physical_size()[0],
                        metrics.physical_size()[1],
                        metrics.logical_size()[0],
                        metrics.logical_size()[1],
                        metrics.scale_factor(),
                        map.reference_extent()[0],
                        map.reference_extent()[1],
                        rect.min().0[0],
                        rect.min().0[1],
                        rect.max().0[0],
                        rect.max().0[1],
                        coverage.origin[0],
                        coverage.origin[1],
                        coverage.size[0],
                        coverage.size[1],
                    );
                    println!("camera,{:?}", map.camera());
                    announced = Some(stamp);
                }
            } else if announced.take().is_some() {
                println!("unavailable");
            }

            let blue = Color::rgba(0.03, 0.22, 0.66, 1.0);
            let gold = Color::rgba(1.0, 0.64, 0.04, 1.0);
            let pointer = frame.pointer();
            let hover = pointer.map_or(Pick2d::Unavailable, |point| point.pick_in(presented));
            for event in frame.pointer_button_events() {
                let pick = event.pick();
                println!(
                    "pointer,{:?},{},generation={},frame={:?},physical={:?},logical={:?},pick={:?}",
                    event.button,
                    if event.pressed { "press" } else { "release" },
                    event.metrics_generation.0,
                    event.presentation().map(|frame| frame.identity.frame_id.0),
                    event.position().map(|point| point.physical().0),
                    event.position().map(|point| point.logical().0),
                    pick,
                );
                if event.button == MouseButton::Left
                    && event.pressed
                    && let Pick2d::Inside { world } = pick
                {
                    placed_marker = Some(world);
                }
            }
            if frame.dropped_pointer_button_events() != 0 {
                println!("pointer-overflow,{}", frame.dropped_pointer_button_events());
            }

            let mut world = frame.world();
            world.fill_rectangle(
                -1600.0,
                -1200.0,
                4000.0,
                3000.0,
                Color::rgba(0.027, 0.045, 0.07, 1.0),
            );
            for n in -20..=40 {
                let coordinate = 40.0 * n as f32;
                let tint = Color::rgba(0.09, 0.15, 0.22, 1.0);
                world.fill_rectangle(coordinate, -800.0, 1.0, 2400.0, tint);
                world.fill_rectangle(-800.0, coordinate, 2400.0, 1.0, tint);
            }
            world.stroke_rectangle(4.0, 4.0, 792.0, 592.0, 4.0, gold);
            world.fill_circle(245.0, 285.0, 80.0, blue);
            world.stroke_circle(245.0, 285.0, 88.0, 4.0, Color::WHITE);
            world.fill_triangle([495.0, 145.0], [599.0, 330.0], [464.0, 302.0], gold);
            world.draw_sprite(*texture, [365.0, 395.0, 100.0, 85.0], Color::WHITE);
            world.fill_rectangle(
                410.0,
                420.0,
                118.0,
                60.0,
                Color::rgba(0.05, 0.17, 0.55, 0.45),
            );
            world.draw_line([-500.0, 540.0], [1400.0, 540.0], 5.0, gold);
            if let Pick2d::Inside { world: point } = hover {
                let [x, y] = point.map(|value| value as f32);
                let bright_blue = Color::rgba(0.12, 0.62, 1.0, 1.0);
                world.draw_line([x - 12.0, y], [x + 12.0, y], 3.0, bright_blue);
                world.draw_line([x, y - 12.0], [x, y + 12.0], 3.0, bright_blue);
            }
            if let Some(point) = placed_marker {
                let [x, y] = point.map(|value| value as f32);
                world.stroke_circle(x, y, 15.0, 3.0, gold);
            }

            let mut overlay = frame.overlay();
            overlay.fill_rectangle(12.0, 12.0, 96.0, 24.0, Color::rgba(0.1, 0.15, 0.22, 1.0));
            overlay.draw_sprite(*texture, [17.0, 15.0, 18.0, 18.0], Color::WHITE);
            overlay.fill_rectangle(41.0, 17.0, 62.0, 4.0, Color::WHITE);
            overlay.fill_rectangle(41.0, 27.0, 38.0, 3.0, gold);
            if let Some(point) = pointer {
                let [x, y] = point.logical().0.map(|value| value as f32);
                let neutral = Color::rgba(0.87, 0.88, 0.9, 1.0);
                overlay.stroke_rectangle(x - 7.0, y - 7.0, 14.0, 14.0, 2.0, neutral);
                if hover == Pick2d::Bar {
                    overlay.draw_line([x - 4.0, y + 4.0], [x + 4.0, y - 4.0], 2.0, neutral);
                }
            }
        },
    )
}
