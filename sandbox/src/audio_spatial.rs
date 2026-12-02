use std::error::Error;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_engine::audio::{
    AudioError, AudioSystem, Listener2d, MixGroup, SoundClass, SoundHandle, SoundSource2d,
};
use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::{Color, Draw2d, InputState, Key, WindowConfig, run};

use self::music::Music;
use self::scene::{ContactAudioCounts, Stage};

mod lab;
mod music;
mod scene;

pub(super) use lab::run_lab;

type Point = [f64; 2];
const RATE: u32 = 48_000;
const RANGE: f64 = 5.5;
fn blue() -> Color {
    Color::rgba(0.24, 0.61, 0.95, 1.0)
}
fn gold() -> Color {
    Color::rgba(0.96, 0.70, 0.24, 1.0)
}
fn neutral() -> Color {
    Color::rgba(0.44, 0.52, 0.61, 1.0)
}
const GROUPS: [MixGroup; 3] = [MixGroup::Master, MixGroup::Effects, MixGroup::Music];

struct Demo {
    audio: AudioSystem,
    stage: Stage,
    music: Music,
    ambient: SoundHandle,
    impact: SoundHandle,
    sensor: SoundHandle,
    listener: Point,
    angle: f64,
    selected_group: MixGroup,
    diagnostics: ContactAudioCounts,
    elapsed: Duration,
    physics_failed: bool,
    audible: Option<bool>,
}

impl Demo {
    fn new(mut audio: AudioSystem) -> Result<Self, Box<dyn Error>> {
        let impact = effect(&mut audio, 0.14, |t| {
            (920.0 * t - 2200.0 * t * t, 0.11 * (-22.0 * t).exp())
        })?;
        let sensor = effect(&mut audio, 0.15, |t| (740.0 * t + 1600.0 * t * t, 0.10))?;
        let ambient = effect(&mut audio, 0.4, |t| (160.0 * t, 0.035))?;
        let music = Music::register(&mut audio)?;
        for (group, gain) in [
            (MixGroup::Master, 0.45),
            (MixGroup::Effects, 0.8),
            (MixGroup::Music, 0.55),
        ] {
            audio.set_group_gain(group, gain)?;
        }
        let mut demo = Self {
            stage: Stage::build(false, false)?,
            audio,
            music,
            ambient,
            impact,
            sensor,
            listener: [-4.0, -1.3],
            angle: 0.0,
            selected_group: MixGroup::Master,
            diagnostics: ContactAudioCounts::default(),
            elapsed: Duration::ZERO,
            physics_failed: false,
            audible: None,
        };
        println!(
            "Spatial audio startup | status={:?} assets={}",
            demo.audio.status(),
            demo.audio.stats().live_sounds
        );
        demo.start_scene_loop(demo.listener());
        Ok(demo)
    }

    fn listener(&self) -> Listener2d {
        Listener2d::new(self.listener, [self.angle.cos(), self.angle.sin()])
            .expect("bounded demo listener")
    }

    fn start_scene_loop(&mut self, listener: Listener2d) {
        match self
            .audio
            .play_positional(self.ambient, listener, emitter(self.stage.emitter), true)
        {
            Ok(Some(voice)) => {
                self.stage.loop_voice = Some(voice);
                println!("Spatial scene loop started");
            }
            Ok(None) => {}
            Err(error) => println!("Spatial scene loop unavailable: {error}"),
        }
    }

    fn replace_stage(&mut self, listener: Listener2d, reject: bool) {
        match Stage::build(!self.stage.variant, reject) {
            Ok(mut staged) => {
                staged.runtime.set_paused(self.stage.runtime.is_paused());
                let prior = std::mem::replace(&mut self.stage, staged);
                let stopped = prior
                    .loop_voice
                    .is_some_and(|voice| self.audio.stop(voice).is_ok());
                println!(
                    "Spatial scene activated | old_loop_stopped={stopped} music_active={}",
                    self.music.active()
                );
                if prior.loop_voice.is_some() {
                    self.start_scene_loop(listener);
                }
                self.physics_failed = false;
            }
            Err(error) => println!(
                "Spatial scene rejected | loop_retained={} music_active={} | {error}",
                self.stage.loop_voice.is_some(),
                self.music.active()
            ),
        }
    }

    fn update(&mut self, delta: Duration, input: &InputState, draw: &mut Draw2d) {
        if let Some(error) = self.audio.poll().last_stream_error {
            println!("Spatial stream diagnostic: {error}");
        }
        let seconds = delta.as_secs_f64();
        move_point(
            &mut self.listener,
            input,
            [Key::A, Key::D, Key::S, Key::W],
            seconds,
        );
        move_point(
            &mut self.stage.emitter,
            input,
            [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowDown,
                Key::ArrowUp,
            ],
            seconds,
        );
        self.angle = (self.angle + 2.0 * seconds * axis(input, Key::Q, Key::E))
            .rem_euclid(std::f64::consts::TAU);
        let listener = self.listener();
        if input.is_key_pressed(Key::F2) {
            controls();
        }
        self.mix_controls(input);
        self.music.update(seconds as f32, input, &mut self.audio);
        if input.is_key_pressed(Key::F5) || input.is_key_pressed(Key::F6) {
            self.replace_stage(listener, input.is_key_pressed(Key::F6));
        }
        if input.is_key_pressed(Key::L) {
            if let Some(voice) = self.stage.loop_voice.take() {
                let _ = self.audio.stop(voice);
                println!("Spatial scene loop stopped");
            } else {
                self.start_scene_loop(listener);
            }
        }
        let source = emitter(self.stage.emitter);
        let levels = listener.levels(source).expect("bounded demo positions");
        let audible = levels.gain > 0.0;
        if self.audible != Some(audible) {
            self.audible = Some(audible);
            println!(
                "Spatial emitter | in_range={audible} gain={:.3} pan={:.3}",
                levels.gain, levels.pan
            );
        }
        if let Some(voice) = self.stage.loop_voice
            && self.audio.update_position(voice, listener, source).is_err()
        {
            self.stage.loop_voice = None;
        }
        if input.is_key_pressed(Key::Enter) {
            let result = self
                .audio
                .play_positional(self.impact, listener, source, false);
            println!(
                "Spatial one-shot | {}",
                match result {
                    Ok(Some(_)) => "admitted".into(),
                    Ok(None) => "skipped outside audible range".into(),
                    Err(error) => error.to_string(),
                }
            );
        }
        if input.is_key_pressed(Key::P) {
            let paused = !self.stage.runtime.is_paused();
            self.stage.runtime.set_paused(paused);
            self.physics_failed = false;
            println!("Spatial physics | paused={paused}");
        }
        self.advance_contacts(delta, listener);
        self.draw(draw, audible);
    }

    fn advance_contacts(&mut self, delta: Duration, listener: Listener2d) {
        if !self.physics_failed {
            match self.stage.runtime.update(delta, false, |_| Ok(())) {
                Ok(report) => {
                    let counts = self.stage.delivery.consume(
                        &self.stage.runtime,
                        &report,
                        |transition, pos| {
                            let sound = if transition == ContactTransition::PhysicalBegin {
                                self.impact
                            } else {
                                self.sensor
                            };
                            self.audio.play_positional(
                                sound,
                                listener,
                                SoundSource2d::new(pos, RANGE * 1.5, 0.7)?,
                                false,
                            )
                        },
                    );
                    let totals = &mut self.diagnostics;
                    totals.impacts += counts.impacts;
                    totals.sensor_enters += counts.sensor_enters;
                    totals.admitted += counts.admitted;
                    totals.silent += counts.silent;
                    totals.rejected += counts.rejected;
                    if let Some(failure) = report.failure {
                        self.physics_failed = true;
                        eprintln!("Spatial physics paused after tick failure: {failure}");
                    }
                }
                Err(error) => {
                    self.physics_failed = true;
                    eprintln!("Spatial physics update failed: {error}");
                }
            }
        }
        self.elapsed += delta;
        if self.elapsed >= Duration::from_secs(1) {
            let counts = std::mem::take(&mut self.diagnostics);
            self.elapsed = Duration::ZERO;
            if counts.impacts + counts.sensor_enters != 0 {
                println!(
                    "Spatial contacts | impact={} sensor={} admitted={} silent={} rejected={} tick={}",
                    counts.impacts,
                    counts.sensor_enters,
                    counts.admitted,
                    counts.silent,
                    counts.rejected,
                    self.stage.runtime.physics().completed_ticks()
                );
            }
        }
    }

    fn mix_controls(&mut self, input: &InputState) {
        for (key, group) in [Key::Digit1, Key::Digit2, Key::Digit3]
            .into_iter()
            .zip(GROUPS)
        {
            if input.is_key_pressed(key) {
                self.selected_group = group;
            }
        }
        let group = self.selected_group;
        let settings = self.audio.mix_settings(group);
        let change = f32::from(
            i8::from(input.is_key_pressed(Key::K)) - i8::from(input.is_key_pressed(Key::J)),
        );
        let toggle = input.is_key_pressed(Key::H);
        if change != 0.0 || toggle {
            if toggle {
                let _ = self.audio.set_group_muted(group, !settings.muted);
            }
            if change != 0.0 {
                let _ = self
                    .audio
                    .set_group_gain(group, (settings.gain + change * 0.1).clamp(0.0, 1.0));
            }
            let settings = self.audio.mix_settings(group);
            println!(
                "Spatial mix | group={group:?} gain={:.2} muted={}",
                settings.gain, settings.muted
            );
        }
    }

    fn draw(&self, draw: &mut Draw2d, audible: bool) {
        let (width, height) = draw.viewport_size();
        let screen = Screen {
            midpoint: [width / 2.0, height / 2.0],
            scale: (width / 26.0).min(height / 17.0),
        };
        self.stage.draw(screen, draw);
        let [x, y] = screen.project(self.stage.emitter);
        let outline = if audible { gold() } else { neutral() };
        draw.stroke_circle(
            x,
            y,
            RANGE as f32 * screen.scale,
            1.8,
            Color::rgba(0.94, 0.72, 0.32, 0.55),
        );
        draw.fill_triangle([x, y - 11.0], [x + 11.0, y], [x, y + 11.0], outline);
        draw.fill_triangle([x, y - 11.0], [x, y + 11.0], [x - 11.0, y], outline);
        let [x, y] = screen.project(self.listener);
        draw.fill_triangle(
            [x, y - 12.0],
            [x - 12.0, y + 8.0],
            [x + 12.0, y + 8.0],
            blue(),
        );
        draw.draw_line(
            [x, y],
            [
                x + self.angle.cos() as f32 * 24.0,
                y - self.angle.sin() as f32 * 24.0,
            ],
            3.0,
            blue(),
        );
        for (row, group) in GROUPS.into_iter().enumerate() {
            let y = 18.0 + row as f32 * 21.0;
            let settings = self.audio.mix_settings(group);
            let selected = group == self.selected_group;
            draw.stroke_rectangle(
                17.0,
                y,
                102.0,
                13.0,
                if selected { 2.0 } else { 1.0 },
                neutral(),
            );
            draw.fill_rectangle(
                19.0,
                y + 2.0,
                98.0 * settings.gain,
                9.0,
                if selected { gold() } else { blue() },
            );
            if settings.muted {
                draw.draw_line([17.0, y + 12.0], [119.0, y], 3.0, gold());
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Screen {
    midpoint: [f32; 2],
    scale: f32,
}

impl Screen {
    fn project(self, [x, y]: Point) -> [f32; 2] {
        [
            self.midpoint[0] + self.scale * x as f32,
            self.midpoint[1] - self.scale * y as f32,
        ]
    }
}

fn emitter(position: Point) -> SoundSource2d {
    SoundSource2d::new(position, RANGE, 0.7).expect("bounded demo emitter")
}

fn axis(input: &InputState, negative: Key, positive: Key) -> f64 {
    f64::from(i8::from(input.is_key_down(positive)) - i8::from(input.is_key_down(negative)))
}

fn move_point(point: &mut Point, input: &InputState, keys: [Key; 4], seconds: f64) {
    point[0] = (point[0] + axis(input, keys[0], keys[1]) * 5.0 * seconds).clamp(-8.0, 8.0);
    point[1] = (point[1] + axis(input, keys[2], keys[3]) * 5.0 * seconds).clamp(-4.0, 4.0);
}

fn effect(
    audio: &mut AudioSystem,
    seconds: f32,
    sample: impl Fn(f32) -> (f32, f32),
) -> Result<SoundHandle, AudioError> {
    let pcm = (0..(seconds * RATE as f32) as usize)
        .map(|index| {
            let t = index as f32 / RATE as f32;
            let envelope = (t / 0.006).min(1.0) * ((seconds - t) / 0.018).min(1.0);
            let (phase, amplitude) = sample(t);
            amplitude * envelope * (std::f32::consts::TAU * phase).sin()
        })
        .collect::<Vec<_>>();
    audio.insert_pcm(RATE, 1, &pcm, SoundClass::Effect)
}

fn controls() {
    println!(
        "Spatial audio | WASD listener | Q/E turn | arrows emitter | L emitter loop | Enter local one-shot | P physics pause"
    );
    println!(
        "Mix | 1 Master / 2 Effects / 3 Music | J/K gain | H mute | M music loop | B one shot | N crossfade | Space music pause | X stop music | F5 replace | F6 reject staged scene | F2 help"
    );
}

pub(super) fn run_demo(mut config: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    config.title = "Gamorama5000 Spatial Audio".into();
    let mut demo = match crate::audio_demo::open_audio(args).and_then(Demo::new) {
        Ok(demo) => demo,
        Err(error) => {
            eprintln!("Spatial audio startup: {error}");
            return ExitCode::FAILURE;
        }
    };
    controls();
    let result = run(config, |delta, input, draw| demo.update(delta, input, draw));
    crate::audio_demo::finish(&mut demo.audio, result)
}
