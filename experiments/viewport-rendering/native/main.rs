use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gamorama5000_engine::profiling::{ProfileControl, ProfileEvent, run_profiled_with_textures};
use gamorama5000_engine::{
    Camera2d, Color, Draw2d, InputState, TextureFilter, TextureHandle, WindowConfig,
};

fn scene(
    draw: &mut Draw2d,
    texture: TextureHandle,
    input: &InputState,
    count: u32,
    capture: bool,
    frame: u32,
    stretch: bool,
) {
    let blue = Color::rgba(0.015, 0.19, 0.62, 1.0);
    let gold = Color::rgba(0.93, 0.58, 0.03, 1.0);
    let lines = Color::rgba(0.10, 0.18, 0.28, 1.0);
    let camera = if capture && frame >= 50 {
        Camera2d::new([440.0, 315.0], 0.14, 1.1).unwrap()
    } else {
        Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap()
    };
    draw.set_clear_color(Color::rgba(0.0, 0.0, 0.0, 1.0));
    draw.fill_rectangle(
        0.0,
        0.0,
        800.0,
        600.0,
        Color::rgba(0.025, 0.034, 0.052, 1.0),
    );
    draw.set_camera(camera);
    for x in (0..=800).step_by(40) {
        draw.fill_rectangle(x as f32, 0.0, 1.0, 600.0, lines);
    }
    for y in (0..=600).step_by(40) {
        draw.fill_rectangle(0.0, y as f32, 800.0, 1.0, lines);
    }
    draw.fill_circle(260.0, 255.0, 91.0, blue);
    draw.stroke_circle(260.0, 255.0, 100.0, 4.0, Color::WHITE);
    draw.fill_triangle([540.0, 160.0], [596.0, 278.0], [484.0, 278.0], gold);
    draw.stroke_rectangle(3.0, 3.0, 794.0, 594.0, 4.0, gold);
    draw.fill_rectangle(374.0, 298.0, 52.0, 4.0, Color::WHITE);
    draw.fill_rectangle(398.0, 274.0, 4.0, 52.0, Color::WHITE);
    draw.draw_sprite(texture, [340.0, 360.0, 120.0, 96.0], Color::WHITE);
    for n in 0..count {
        // One shared 8x8 RGBA texture, predictable positions in the bottom strip.
        let x = 12 + (n * 127) % 772;
        let y = 515 + (n * 19) % 65;
        draw.draw_sprite(texture, [x as f32, y as f32, 6.0, 6.0], Color::WHITE);
    }
    // Input is delivered in logical coordinates by the production application.
    let (w, h) = draw.viewport_size();
    let p = if capture {
        Some((f64::from(w) * 0.64, f64::from(h) * 0.62))
    } else {
        input.cursor_position()
    };
    let (w, h) = (f64::from(w), f64::from(h));
    let k = (w / 800.0).min(h / 600.0);
    let (vw, vh) = if stretch {
        (w, h)
    } else {
        (800.0 * k, 600.0 * k)
    };
    if let Some((x, y)) = p {
        let x = (x - (w - vw) / 2.0) * 800.0 / vw;
        let y = (y - (h - vh) / 2.0) * 600.0 / vh;
        if (0.0..800.0).contains(&x)
            && (0.0..600.0).contains(&y)
            && let Some([wx, wy]) = camera.screen_to_world([x, y], (800.0, 600.0))
        {
            draw.stroke_circle(wx as f32, wy as f32, 11.0, 3.0, gold);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let count: u32 = std::env::var("VIEW_SPRITES")?.parse()?;
    assert!(count <= 10_000);
    let capture = std::env::var_os("VIEW_CAPTURE").is_some();
    let stretch = std::env::var("VIEW_POLICY").as_deref() == Ok("stretch");
    let limit = if capture { 76 } else { 72 };
    let started = Instant::now();
    let frames = Rc::new(Cell::new(0));
    let observed = frames.clone();
    let mut samples = Vec::with_capacity(100);
    let result = run_profiled_with_textures(
        WindowConfig {
            title: "Gamorama5000 · 011A viewport research".into(),
            width: 960,
            height: 640,
        },
        |registry| {
            let mut image = Vec::new();
            for y in 0..8 {
                for x in 0..8 {
                    image.extend_from_slice(if (x + y) % 2 == 0 {
                        &[226, 177, 60, 255]
                    } else {
                        &[21, 85, 160, 255]
                    });
                }
            }
            registry.create_rgba8([8, 8], &image, TextureFilter::Nearest)
        },
        move |texture, _, input, draw| {
            if frames.get() >= limit || started.elapsed() > Duration::from_secs(10) {
                return ProfileControl::Exit;
            }
            scene(draw, *texture, input, count, capture, frames.get(), stretch);
            ProfileControl::Continue
        },
        move |event| match event {
            ProfileEvent::Render(r) => {
                if r.presented {
                    observed.set(observed.get() + 1);
                }
                samples.push(r);
                if observed.get() == limit {
                    for s in &samples {
                        println!(
                            "frame,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                            s.presented,
                            s.skipped,
                            s.recoverable_failures,
                            s.commands,
                            s.sprite_vertices,
                            s.draw_calls,
                            s.geometry.as_nanos(),
                            s.serialization.as_nanos(),
                            s.write_buffer.as_nanos(),
                            s.encoding.as_nanos(),
                            s.submit.as_nanos(),
                            s.present.as_nanos(),
                            s.acquisition.as_nanos(),
                            s.total.as_nanos(),
                            s.at.duration_since(started).as_nanos(),
                            s.texture_binds
                        );
                    }
                }
            }
            ProfileEvent::Started(w) => println!(
                "window,{},{}; physical={}x{}; dpi={}; adapter={}; backend={}; type={}; mode={:?}",
                w.logical.0,
                w.logical.1,
                w.physical.0,
                w.physical.1,
                w.scale_factor,
                w.adapter,
                w.backend,
                w.device_type,
                w.present_mode
            ),
            ProfileEvent::Interrupted => println!("window-interrupted"),
            _ => {}
        },
    );
    result?;
    Ok(())
}
