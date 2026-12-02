use std::error::Error;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Duration;

use gamorama5000_engine::audio::{
    AudioStatus, AudioSystem, MixGroup, NativeAudioHealth, SoundClass, SoundHandle, SoundSource2d,
    VoiceHandle,
};
use gamorama5000_engine::physics::events::ContactTransition;
use gamorama5000_engine::{Draw2d, InputState, Key, WindowConfig, run};

use self::{probes::Probes, resources::Bank, spatial::Spatial};
use super::music::Music;
use super::{GROUPS, Screen, Stage, blue, effect, gold, neutral};

mod probes;
mod resources;
mod spatial;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Spatial,
    Stereo,
    Resources,
    Physics,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Spatial, Self::Stereo, Self::Resources, Self::Physics];

    fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    fn allows_music(self) -> bool {
        matches!(self, Self::Spatial | Self::Physics)
    }
}

struct Lab {
    audio: AudioSystem,
    mode: Mode,
    group: MixGroup,
    spatial: Spatial,
    probes: Probes,
    bank: Bank,
    stage: Stage,
    physics_failed: bool,
    impacts: [SoundHandle; 2],
    local: Vec<VoiceHandle>,
    music: Music,
    report_elapsed: Duration,
    stream_errors: u64,
    dropped_errors: Option<u64>,
    reported_health: Option<NativeAudioHealth>,
}

impl Lab {
    fn new(mut audio: AudioSystem) -> Result<Self, Box<dyn Error>> {
        let probes = Probes::register(&mut audio)?;
        let music = Music::register(&mut audio)?;
        let impact = effect(&mut audio, 0.14, |t| {
            (920.0 * t - 2200.0 * t * t, 0.08 * (-22.0 * t).exp())
        })?;
        let sensor = effect(&mut audio, 0.15, |t| (740.0 * t + 1600.0 * t * t, 0.07))?;
        audio.set_master_gain(0.15)?;
        audio.set_group_gain(MixGroup::Effects, 0.8)?;
        audio.set_group_gain(MixGroup::Music, 0.55)?;
        let stage = Stage::build(false, false)?;
        println!("Audio laboratory startup | status={:?}", audio.status());
        report_counts(&audio, "startup");
        Ok(Self {
            audio,
            mode: Mode::Spatial,
            group: MixGroup::Master,
            spatial: Spatial::default(),
            probes,
            bank: Bank::default(),
            stage,
            physics_failed: false,
            impacts: [impact, sensor],
            local: Vec::with_capacity(32),
            music,
            report_elapsed: Duration::ZERO,
            stream_errors: 0,
            dropped_errors: None,
            reported_health: None,
        })
    }

    fn stop_local(&mut self) {
        self.spatial.stop(&mut self.audio);
        for voice in self.local.drain(..) {
            let _ = self.audio.stop(voice);
        }
        self.probes.pending = None;
        self.probes.last = None;
    }

    fn select_mode(&mut self, next: Mode) {
        self.stop_local();
        if self.mode == Mode::Resources {
            self.bank.clear(&mut self.audio);
        }
        if !next.allows_music() {
            self.music.stop(&mut self.audio);
        }
        self.mode = next;
        if next == Mode::Resources {
            self.bank.register(&mut self.audio);
        }
        println!("Lab mode {next:?} | music_active={}", self.music.active());
        report_counts(&self.audio, "mode switch");
    }

    fn reset(&mut self) {
        self.stop_local();
        match self.mode {
            Mode::Spatial => self.spatial = Spatial::default(),
            Mode::Stereo => {}
            Mode::Resources => {
                self.bank.clear(&mut self.audio);
                self.bank.register(&mut self.audio);
            }
            Mode::Physics => match Stage::build(false, false) {
                Ok(stage) => {
                    self.stage = stage;
                    self.physics_failed = false;
                }
                Err(error) => println!("Lab physics reset rejected | {error}"),
            },
        }
        println!(
            "Lab reset {:?} | music_active={}",
            self.mode,
            self.music.active()
        );
        report_counts(&self.audio, "reset");
    }

    fn frame(&mut self, delta: Duration, input: &InputState, draw: &mut Draw2d) {
        let report = self.audio.poll();
        self.stream_errors = self
            .stream_errors
            .saturating_add(report.stream_errors as u64);
        self.dropped_errors = report.dropped_stream_errors;
        if let Some(error) = report.last_stream_error {
            println!("Lab stream diagnostic | {error}");
        }
        if self.mode == Mode::Resources
            && (report.reclaimed_voices != 0 || report.reclaimed_sounds != 0)
        {
            println!(
                "Lab poll reclaimed voices={} assets={}",
                report.reclaimed_voices, report.reclaimed_sounds
            );
            report_counts(&self.audio, "polled");
        }
        self.local
            .retain(|&voice| self.audio.voice_state(voice).is_ok());
        let pressed = |key| input.is_key_pressed(key);
        if pressed(Key::F1) {
            self.select_mode(self.mode.next());
        }
        if pressed(Key::F2) {
            help();
        }
        if pressed(Key::R) {
            self.reset();
        }
        self.mix(input);
        if self.mode.allows_music() {
            self.music
                .update(delta.as_secs_f32(), input, &mut self.audio);
        }
        match self.mode {
            Mode::Spatial => {
                self.spatial.controls(input, delta.as_secs_f64());
                if pressed(Key::Backspace) {
                    self.stop_local();
                } else {
                    self.spatial
                        .transport(input, &mut self.audio, self.probes.mono);
                    if pressed(Key::Enter) {
                        let options = self.spatial.options(false);
                        if options.gain <= 0.001 {
                            println!("Lab spatial one-shot skipped at digital silence");
                        } else {
                            match self.audio.play(self.probes.mono, options) {
                                Ok(voice) => {
                                    self.local.push(voice);
                                    println!("Lab spatial one-shot admitted");
                                }
                                Err(error) => println!("Lab spatial one-shot rejected | {error}"),
                            }
                        }
                    }
                }
            }
            Mode::Stereo => {
                if pressed(Key::Backspace) {
                    self.stop_local();
                }
                if let Some(probe) = Probes::request(input) {
                    self.probes.pending = Some(probe);
                }
                if let Some(voice) = self.probes.dispatch(&mut self.audio) {
                    self.local.push(voice);
                }
            }
            Mode::Resources => self.bank.controls(&mut self.audio, input),
            Mode::Physics => self.physics(delta, input),
        }
        let health = self.audio.native_health();
        if health != self.reported_health {
            self.reported_health = health;
            println!(
                "Lab native health | available={} snapshot={health:?}",
                health.is_some_and(NativeAudioHealth::is_available)
            );
        }
        self.report_elapsed += delta;
        if pressed(Key::F3)
            || (self.mode == Mode::Spatial && self.report_elapsed >= Duration::from_secs(1))
        {
            self.report(pressed(Key::F3));
            self.report_elapsed = Duration::ZERO;
        }
        self.draw(draw);
    }

    fn mix(&mut self, input: &InputState) {
        for (key, group) in [Key::Digit1, Key::Digit2, Key::Digit3]
            .into_iter()
            .zip(GROUPS)
        {
            if input.is_key_pressed(key) {
                self.group = group;
            }
        }
        let amount = change(input, Key::J, Key::K);
        let toggle = input.is_key_pressed(Key::H);
        if amount == 0.0 && !toggle {
            return;
        }
        let before = self.audio.mix_settings(self.group);
        if toggle {
            let _ = self.audio.set_group_muted(self.group, !before.muted);
        }
        if amount != 0.0 {
            let _ = self
                .audio
                .set_group_gain(self.group, (before.gain + 0.05 * amount).clamp(0.0, 1.0));
        }
        println!(
            "Lab mix {:?} requested={:?}",
            self.group,
            self.audio.mix_settings(self.group)
        );
    }

    fn physics(&mut self, delta: Duration, input: &InputState) {
        self.spatial.move_listener(input, delta.as_secs_f64());
        if input.is_key_pressed(Key::P) {
            let paused = !self.stage.runtime.is_paused();
            self.stage.runtime.set_paused(paused);
            println!("Lab physics paused={paused}");
        }
        if self.physics_failed {
            return;
        }
        let listener = self.spatial.listener();
        match self.stage.runtime.update(delta, false, |_| Ok(())) {
            Ok(report) => {
                let counts = self.stage.delivery.consume(
                    &self.stage.runtime,
                    &report,
                    |transition, position| {
                        let sound =
                            self.impacts[usize::from(transition == ContactTransition::SensorEnter)];
                        let result = self.audio.play_positional(
                            sound,
                            listener,
                            SoundSource2d::new(position, 13.0, 0.65)?,
                            false,
                        )?;
                        if let Some(voice) = result {
                            self.local.push(voice);
                        }
                        Ok(result)
                    },
                );
                if counts.impacts + counts.sensor_enters > 0 {
                    println!(
                        "Lab physics tick={} {counts:?}",
                        self.stage.runtime.physics().completed_ticks()
                    );
                }
                if let Some(error) = report.failure {
                    self.physics_failed = true;
                    println!("Lab physics tick failed | {error}");
                }
            }
            Err(error) => {
                self.physics_failed = true;
                println!("Lab physics update failed | {error}");
            }
        }
    }

    fn report(&mut self, full: bool) {
        if self.mode == Mode::Spatial {
            self.spatial.report(self.spatial.observed(&mut self.audio));
        }
        if full {
            println!(
                "Lab diagnostics | mode={:?} status={:?} stream_errors={} dropped={:?}",
                self.mode,
                self.audio.status(),
                self.stream_errors,
                self.dropped_errors
            );
            let health = self.audio.native_health();
            println!(
                "Lab output snapshot | available={} health={health:?} last_stream_error={:?}",
                health.is_some_and(NativeAudioHealth::is_available),
                self.audio.last_native_stream_error()
            );
            report_counts(&self.audio, "snapshot");
            for group in GROUPS {
                println!(
                    "Lab mix {group:?} requested={:?}",
                    self.audio.mix_settings(group)
                );
            }
            println!(
                "Lab observed | music={:?} bank_selected={:?}",
                self.music.observed(&mut self.audio),
                self.bank.selected(&mut self.audio)
            );
        }
    }

    fn draw(&mut self, draw: &mut Draw2d) {
        let (width, height) = draw.viewport_size();
        let screen = Screen {
            midpoint: [width * 0.5, height * 0.5],
            scale: (width / 35.0).min(height / 29.0),
        };
        match self.mode {
            Mode::Spatial => self.spatial.draw(screen, draw),
            Mode::Stereo => self.probes.draw(draw),
            Mode::Resources => {}
            Mode::Physics => {
                self.stage.draw(screen, draw);
                self.spatial.draw_listener(screen, draw);
            }
        }
        for (row, group) in GROUPS.into_iter().enumerate() {
            let y = 18.0 + row as f32 * 20.0;
            let request = self.audio.mix_settings(group);
            let selected = self.group == group;
            draw.stroke_rectangle(
                16.0,
                y,
                124.0,
                13.0,
                if selected { 2.0 } else { 1.0 },
                neutral(),
            );
            draw.fill_rectangle(
                18.0,
                y + 2.0,
                120.0 * request.gain,
                9.0,
                if selected { gold() } else { blue() },
            );
            if request.muted {
                draw.draw_line([16.0, y + 13.0], [140.0, y], 2.0, gold());
            }
        }
        for (index, mode) in Mode::ALL.into_iter().enumerate() {
            let x = width * 0.5 + 26.0 * (index as f32 - 1.5);
            draw.stroke_circle(x, 26.0, 8.0, 2.0, neutral());
            if self.mode == mode {
                draw.fill_circle(x, 26.0, 5.0, gold());
            }
        }
        let stats = self.audio.stats();
        let effects = self.audio.occupied_voices(SoundClass::Effect);
        let music = self.audio.occupied_voices(SoundClass::Music);
        let spacing = (width / 22.0).clamp(6.0, 40.0);
        for (count, size, row, color) in [(effects, 30, 0, blue()), (music, 2, 2, gold())] {
            for slot in 0..size {
                let x = 18.0 + (slot % 15) as f32 * spacing;
                let y = height - 75.0 + (row + slot / 15) as f32 * 19.0;
                let size = (spacing - 3.0).min(24.0);
                draw.stroke_rectangle(x, y, size, 13.0, 1.0, neutral());
                if slot < count {
                    draw.fill_rectangle(x + 2.0, y + 2.0, size - 4.0, 9.0, color);
                }
            }
        }
        if stats.retired_sounds != 0 {
            draw.stroke_rectangle(width - 50.0, height - 53.0, 26.0, 26.0, 3.0, gold());
        }
        let observed = match self.mode {
            Mode::Resources => self.bank.selected(&mut self.audio),
            Mode::Spatial => self.spatial.observed(&mut self.audio),
            _ => None,
        };
        let paused = observed.is_some_and(|state| state.paused)
            || (self.mode == Mode::Physics && self.stage.runtime.is_paused());
        if paused {
            for x in [width - 91.0, width - 80.0] {
                draw.fill_rectangle(x, 19.0, 5.0, 18.0, gold());
            }
        }
        if self.audio.status() == AudioStatus::Disabled {
            draw.draw_line([width - 51.0, 18.0], [width - 27.0, 41.0], 3.0, neutral());
            draw.draw_line([width - 51.0, 41.0], [width - 27.0, 18.0], 3.0, neutral());
        } else if self
            .audio
            .native_health()
            .is_some_and(|health| !health.is_available())
        {
            let center = [width - 39.0, 30.0];
            let points = [
                [center[0], 17.0],
                [center[0] + 13.0, 30.0],
                [center[0], 43.0],
                [center[0] - 13.0, 30.0],
            ];
            for (index, point) in points.into_iter().enumerate() {
                draw.draw_line(point, points[(index + 1) % points.len()], 2.0, gold());
            }
        }
    }
}

fn change(input: &InputState, minus: Key, plus: Key) -> f32 {
    f32::from(i8::from(input.is_key_pressed(plus)) - i8::from(input.is_key_pressed(minus)))
}

fn report_counts(audio: &AudioSystem, context: &str) {
    let s = audio.stats();
    println!(
        "Lab counts | {context} | live={} retired={} bytes={} occupied={} controllable={} effects={} music={}",
        s.live_sounds,
        s.retired_sounds,
        s.retained_bytes,
        s.occupied_voices,
        s.controllable_voices,
        audio.occupied_voices(SoundClass::Effect),
        audio.occupied_voices(SoundClass::Music)
    );
}

fn help() {
    println!(
        "Lab | F1 next mode (Spatial/Stereo/Resources/Physics) | F2 help | F3 snapshot | R reset"
    );
    println!("Mix (all modes) | 1/2/3 Master/Effects/Music | J/K gain | H mute");
    println!(
        "Spatial | WASD listener | Q/E heading | arrows emitter | Tab 2m orbit | V pan model | C curve | Z/U range | 5/6 near radius | F/G base gain | T/Y voice gain | I/O rate | 7/8/9 manual pan, 0 model | L loop | Enter one-shot | P pause voice | Backspace stop"
    );
    println!(
        "Stereo | 4/5/6 content left/center/right | 7/9 panned mono | F4 WAV | Backspace stop"
    );
    println!(
        "Resources | F/G fill effects/music | T/Y add one | Tab select effect | Space pause/resume | U unload effect asset | B register | Backspace stop bank"
    );
    println!("Physics | WASD listener | Q/E heading | P pause physics | R reset fixture");
    println!("Music (Spatial/Physics) | M loop | B one-shot | N crossfade | Space pause | X stop");
}

pub(crate) fn run_lab(mut config: WindowConfig, args: impl Iterator<Item = OsString>) -> ExitCode {
    config.title = "Gamorama5000 Audio Laboratory".into();
    let mut lab = match crate::audio_demo::open_audio(args).and_then(Lab::new) {
        Ok(lab) => lab,
        Err(error) => {
            eprintln!("Audio laboratory startup: {error}");
            return ExitCode::FAILURE;
        }
    };
    help();
    let result = run(config, |delta, input, draw| lab.frame(delta, input, draw));
    crate::audio_demo::finish(&mut lab.audio, result)
}

#[cfg(test)]
mod tests;
