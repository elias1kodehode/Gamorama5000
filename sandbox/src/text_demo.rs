use std::ffi::OsStr;
use std::sync::Arc;
use std::time::Duration;

use gamorama5000_engine::presentation::{PresentationConfig, PresentationFrame};
use gamorama5000_engine::text::{
    FontHandle, Fonts, HorizontalAlign, TextLayout, TextStyle, VerticalAlign,
};
use gamorama5000_engine::viewport::Visibility2d;
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, TextureFilter, TextureHandle,
    TextureRegistry, Transform2d, WindowConfig, run_presented_with_textures,
};

const FIT: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};
fn blue() -> Color {
    Color::rgba(0.23, 0.57, 1.0, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.68, 0.09, 1.0)
}
fn neutral() -> Color {
    Color::rgba(0.79, 0.84, 0.90, 1.0)
}
fn bar() -> Color {
    Color::rgba(0.015, 0.021, 0.038, 1.0)
}
const INITIAL: [f64; 2] = [400.0, 300.0];

fn sprite(
    store: &mut TextureRegistry<'_>,
) -> Result<TextureHandle, gamorama5000_engine::TextureError> {
    store.create_rgba8(
        [2, 2],
        &[
            22, 70, 146, 255, 35, 103, 193, 255, 35, 103, 193, 255, 22, 70, 146, 255,
        ],
        TextureFilter::Nearest,
    )
}

struct Demo {
    fonts: Fonts,
    font: FontHandle,
    title: TextLayout,
    language: TextLayout,
    world: TextLayout,
    clipped: TextLayout,
    ordering: TextLayout,
    calibration: TextLayout,
    repeated: TextLayout,
    stress: Vec<TextLayout>,
    timer: TextLayout,
    currency: TextLayout,
    second: u32,
    elapsed: f64,
    tick: u32,
    center: [f64; 2],
    angle: f64,
    zoom: f64,
}

fn layout(
    fonts: &mut Fonts,
    face: FontHandle,
    text: &str,
    size: f32,
    line_align: HorizontalAlign,
) -> TextLayout {
    fonts
        .layout(face, text, TextStyle { size, line_align })
        .expect("validated demo label")
}

impl Demo {
    fn new(measure: bool) -> Self {
        let mut fonts = Fonts::new();
        let font = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .expect("approved Noto Sans fixture");
        let mut label = |s, size, align| layout(&mut fonts, font, s, size, align);
        let start = HorizontalAlign::Start;
        let title = label("Gamorama5000", 44.0, start);
        let language = label(
            "Vær så god!  æ ø å Æ Ø Å\nCafé / Cafe\u{301}   j / x\u{30a}   Missing: \u{ff21}",
            18.0,
            start,
        );
        let world = label(
            "Blue · World label\nMidtstilt / centered",
            25.0,
            HorizontalAlign::Center,
        );
        let clipped = label("CLIPPED WORLD", 34.0, start);
        let ordering = label("Gold over sprite", 26.0, start);
        let calibration = label("A", 18.0, start);
        let repeated = label("Blue beacon 07", 18.0, start);
        let timer = label("Survived 00:00", 21.0, start);
        let currency = label("Gull 000", 21.0, start);
        let mut stress = Vec::new();
        if measure {
            // Accepted Latin input across several high-resolution buckets.
            let alphabet = concat!(
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()[]{}+=?",
                "æøåÆØÅÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝàáâãäåçèéêëìíîïñòóôõöùúûüýÿ"
            );
            for em in [128.0, 112.0, 96.0, 80.0, 64.0] {
                stress.push(label(alphabet, em, start));
            }
        }
        Self {
            fonts,
            font,
            title,
            language,
            world,
            clipped,
            ordering,
            calibration,
            repeated,
            stress,
            timer,
            currency,
            second: 0,
            elapsed: 0.0,
            tick: 0,
            center: INITIAL,
            angle: 0.0,
            zoom: 1.0,
        }
    }

    fn update(
        &mut self,
        delta: Duration,
        input: &InputState,
        frame: &mut PresentationFrame,
        sprite: TextureHandle,
        sequence: bool,
        workload: Workload,
    ) -> Duration {
        self.tick += 1;
        let dt = delta.as_secs_f64();
        self.elapsed += dt;
        if sequence {
            if self.tick == 90 {
                self.center = [475.0, 275.0];
                self.angle = 0.31;
                self.zoom = 1.35;
            }
        } else if workload == Workload::Demo {
            if input.is_key_pressed(Key::R) {
                (self.center, self.angle, self.zoom) = (INITIAL, 0.0, 1.0);
            }
            let axis = |positive, negative| {
                f64::from(
                    i32::from(input.is_key_down(positive)) - i32::from(input.is_key_down(negative)),
                )
            };
            self.center[0] += axis(Key::ArrowRight, Key::ArrowLeft) * dt * 210.0;
            self.center[1] += axis(Key::ArrowDown, Key::ArrowUp) * dt * 210.0;
            self.angle += axis(Key::E, Key::Q) * dt;
            self.zoom = (self.zoom * (axis(Key::X, Key::Z) * dt).exp()).clamp(0.25, 4.0);
        } else if workload == Workload::Buckets {
            self.zoom = [0.7, 1.0, 1.8, 2.6][(self.tick as usize / 15) % 4];
        } else {
            self.zoom = 1.0;
        }
        frame.set_view(
            FIT,
            Camera2d::new(self.center, self.angle, self.zoom).unwrap(),
        );
        if sequence && let Some(presented) = frame.last_presented() {
            let phase = match self.tick {
                24 => "initial",
                110 => "camera",
                170 => "resize",
                _ => "",
            };
            if !phase.is_empty() {
                let m = presented.mapping.metrics();
                println!(
                    "sequence,{phase},{:?},{:?},{},{:?},{},{}",
                    m.physical_size(),
                    m.logical_size(),
                    m.scale_factor(),
                    self.center,
                    self.angle,
                    self.zoom
                );
            }
        }
        let second = if sequence {
            if self.tick < 90 { 0 } else { 14 }
        } else if workload == Workload::Changing {
            self.tick
        } else if workload == Workload::Demo {
            self.elapsed as u32
        } else {
            0
        };
        let mut layout_time = Duration::ZERO;
        if second != self.second {
            self.second = second;
            let started = std::time::Instant::now();
            self.timer = layout(
                &mut self.fonts,
                self.font,
                &format!("Survived {:02}:{:02}", second / 60, second % 60),
                21.0,
                HorizontalAlign::Start,
            );
            self.currency = layout(
                &mut self.fonts,
                self.font,
                &format!("Gull {:03}", second.saturating_mul(7)),
                21.0,
                HorizontalAlign::Start,
            );
            layout_time = started.elapsed();
        }

        #[cfg(feature = "profiling")]
        let with_text = !matches!(workload, Workload::Control | Workload::DenseControl);
        #[cfg(not(feature = "profiling"))]
        let with_text = true;
        let mut world = frame.world();
        world.fill_rectangle(
            -1500.0,
            -1500.0,
            3800.0,
            3600.0,
            Color::rgba(0.037, 0.065, 0.105, 1.0),
        );
        for x in (0..=800).step_by(80) {
            world.fill_rectangle(
                x as f32,
                0.0,
                1.0,
                600.0,
                Color::rgba(0.07, 0.11, 0.17, 1.0),
            );
        }
        for y in (0..=600).step_by(60) {
            world.fill_rectangle(
                0.0,
                y as f32,
                800.0,
                1.0,
                Color::rgba(0.07, 0.11, 0.17, 1.0),
            );
        }
        world.fill_rectangle(
            220.0,
            234.0,
            360.0,
            132.0,
            Color::rgba(0.055, 0.12, 0.22, 1.0),
        );
        world.stroke_rectangle(220.0, 234.0, 360.0, 132.0, 2.0, blue());
        if with_text {
            let anchor = self
                .world
                .anchor_in(
                    [220.0, 234.0, 360.0, 132.0],
                    HorizontalAlign::Center,
                    VerticalAlign::Middle,
                )
                .unwrap();
            world.draw_layout(&self.world, anchor, blue()).unwrap();
            world
                .draw_layout(&self.clipped, [-128.0, 420.0], gold())
                .unwrap();
            if workload == Workload::Buckets {
                world.set_transform(Transform2d::new([410.0, 385.0], 0.18, 1.25).unwrap());
                world
                    .draw_layout(&self.repeated, [0.0; 2], neutral())
                    .unwrap();
            }
        }
        let mut overlay = frame.overlay();
        overlay.fill_rectangle(16.0, 14.0, 502.0, 175.0, bar());
        overlay.fill_rectangle(16.0, 14.0, 3.0, 175.0, blue());
        overlay.fill_rectangle(16.0, 205.0, 306.0, 78.0, bar());
        overlay.draw_sprite(sprite, [24.0, 219.0, 280.0, 46.0], Color::WHITE);
        if with_text {
            overlay
                .draw_layout(&self.title, [30.0, 20.0], neutral())
                .unwrap();
            overlay
                .draw_layout(&self.language, [31.0, 83.0], neutral())
                .unwrap();
            overlay
                .draw_layout(&self.timer, [32.0, 145.0], blue())
                .unwrap();
            overlay
                .draw_layout(&self.currency, [261.0, 145.0], gold())
                .unwrap();
            overlay
                .draw_layout(
                    &self.ordering,
                    [37.0, 221.0],
                    Color::rgba(1.0, 0.68, 0.09, 0.55),
                )
                .unwrap();
        }
        overlay.fill_rectangle(
            203.0,
            245.0,
            81.0,
            11.0,
            Color::rgba(0.07, 0.12, 0.24, 0.74),
        );
        #[cfg(feature = "profiling")]
        if matches!(workload, Workload::Dense | Workload::DenseControl) {
            for index in 0..384 {
                let x = 15.0 + (index % 9) as f32 * 134.0;
                let y = 303.0 + (index / 9) as f32 * 24.0;
                if with_text {
                    overlay
                        .draw_layout(&self.repeated, [x, y], neutral())
                        .unwrap();
                }
            }
        }
        if workload == Workload::Exhausted {
            for label in &self.stress {
                overlay
                    .draw_layout(label, [24.0, 360.0], neutral())
                    .unwrap();
            }
        }
        if sequence {
            overlay.fill_rectangle(540.0, 30.0, 125.0, 76.0, Color::rgba(0.0, 0.0, 0.0, 1.0));
            for (x, tint) in [
                (551.0, Color::WHITE),
                (590.0, Color::rgba(1.0, 0.0, 0.0, 0.5)),
                (629.0, gold()),
            ] {
                for origin in [x, x + 14.0] {
                    overlay
                        .draw_layout(
                            &self.calibration,
                            self.calibration.anchor_at_baseline([origin, 73.0]).unwrap(),
                            tint,
                        )
                        .unwrap();
                }
            }
        }
        layout_time
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Workload {
    Demo,
    #[cfg(feature = "profiling")]
    Cold,
    #[cfg(feature = "profiling")]
    Control,
    #[cfg(feature = "profiling")]
    Resident,
    Changing,
    #[cfg(feature = "profiling")]
    DenseControl,
    #[cfg(feature = "profiling")]
    Dense,
    Buckets,
    Exhausted,
}

pub(crate) fn run(
    mut config: WindowConfig,
    option: Option<&OsStr>,
) -> Result<(), ApplicationError> {
    config.title = "Gamorama5000 Text Demo".into();
    config.width = 1100;
    config.height = 680;
    let sequence = option == Some(OsStr::new("--validation-sequence"));
    let settings = PresentationConfig {
        visibility: FIT,
        camera: Camera2d::new(INITIAL, 0.0, 1.0).unwrap(),
        background: bar(),
    };
    match option.and_then(OsStr::to_str) {
        #[cfg(feature = "profiling")]
        Some("--measure") => return measure(config, settings),
        Some("--validation-sequence") | None => {}
        _ => {
            return Err(ApplicationError::EventLoopRun(
                "Use --text-demo [--validation-sequence | --measure (profiling feature)]".into(),
            ));
        }
    }
    println!("Arrows pan, Q/E rotate, Z/X zoom, R resets.");
    let mut demo = Demo::new(false);
    run_presented_with_textures(
        config,
        settings,
        sprite,
        move |sprite, delta, input, frame| {
            demo.update(delta, input, frame, *sprite, sequence, Workload::Demo);
        },
    )
}

#[cfg(feature = "profiling")]
fn measure(config: WindowConfig, settings: PresentationConfig) -> Result<(), ApplicationError> {
    use gamorama5000_engine::profiling::{
        ProfileControl, ProfileEvent, run_profiled_presented_with_textures,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Instant;
    let origin = Instant::now();
    let mut demo = Demo::new(true);
    let stamp = Rc::new(Cell::new((0, Workload::Cold, Duration::ZERO)));
    let update_stamp = stamp.clone();
    println!(
        "sample,tick,workload,elapsed_ns,layout_ns,prepare_ns,raster_ns,upload_ns,text_geometry_ns,encode_ns,requested,hits,misses,attempts,new_residents,empty,deferred,rejected,fallback,failures,pages,entries,area,accepted_bytes,queue_bytes,writes,page_creates,vertices,batches"
    );
    run_profiled_presented_with_textures(
        config,
        settings,
        sprite,
        move |sprite, delta, input, frame| {
            let mode = match demo.tick {
                0..12 => Workload::Cold,
                12..102 => Workload::Control,
                102..192 => Workload::Resident,
                192..282 => Workload::Changing,
                282..372 => Workload::DenseControl,
                372..462 => Workload::Dense,
                462..562 => Workload::Buckets,
                562..692 => Workload::Exhausted,
                _ => return ProfileControl::Exit,
            };
            let time = demo.update(delta, input, frame, *sprite, false, mode);
            update_stamp.set((demo.tick, mode, time));
            ProfileControl::Continue
        },
        move |event| match event {
            ProfileEvent::Started(window) => println!("window,{window:?}"),
            ProfileEvent::Render(r) if r.presented => {
                let (tick, mode, layout) = stamp.get();
                let t = r.text;
                println!(
                    "sample,{tick},{mode:?},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    r.at.duration_since(origin).as_nanos(),
                    layout.as_nanos(),
                    r.geometry.as_nanos(),
                    t.raster.as_nanos(),
                    t.upload.as_nanos(),
                    t.geometry.as_nanos(),
                    r.encoding.as_nanos(),
                    t.requested,
                    t.cache_hits,
                    t.cache_misses,
                    t.raster_attempts,
                    t.new_residents,
                    t.empty,
                    t.deferred,
                    t.rejected,
                    t.fallback,
                    t.raster_failures,
                    t.atlas_pages,
                    t.cache_entries,
                    t.padded_occupied_area,
                    t.accepted_coverage_bytes,
                    t.queue_coverage_bytes,
                    t.queue_writes,
                    t.pages_created,
                    t.vertices,
                    t.batches
                );
            }
            _ => {}
        },
    )
}
