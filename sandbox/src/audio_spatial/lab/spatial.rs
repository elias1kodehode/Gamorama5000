use gamorama5000_engine::audio::{
    AudioError, AudioSystem, Listener2d, PlayOptions, SoundHandle, SoundSource2d, SpatialLevels,
    VoiceHandle, VoiceState,
};
use gamorama5000_engine::{Draw2d, InputState, Key};

use super::super::{Point, Screen, axis, blue, gold, move_point, neutral};
use super::change;

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum PanModel {
    #[default]
    Range,
    Direction,
    Near,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Curve {
    #[default]
    Linear,
    Squared,
    Smoothstep,
}

pub(super) struct Spatial {
    pub listener: Point,
    pub source: Point,
    pub angle: f64,
    range: f64,
    near: f64,
    base: f32,
    voice_gain: f32,
    rate: f64,
    pan: PanModel,
    curve: Curve,
    manual_pan: Option<f32>,
    voice: Option<VoiceHandle>,
    looping: bool,
    orbit: Option<f64>,
    applied: Option<SpatialLevels>,
}

impl Default for Spatial {
    fn default() -> Self {
        Self {
            listener: [0.0, 0.0],
            source: [2.0, 0.0],
            angle: 0.0,
            range: 8.0,
            near: 3.0,
            base: 0.8,
            voice_gain: 1.0,
            rate: 1.0,
            pan: PanModel::Range,
            curve: Curve::Linear,
            manual_pan: None,
            voice: None,
            looping: true,
            orbit: None,
            applied: None,
        }
    }
}

impl Spatial {
    fn right(&self) -> Point {
        [self.angle.cos(), self.angle.sin()]
    }

    pub fn listener(&self) -> Listener2d {
        Listener2d::new(self.listener, self.right()).expect("bounded lab listener")
    }

    fn measure(&self) -> Result<(f64, SpatialLevels), AudioError> {
        let right = self.right();
        let listener = Listener2d::new(self.listener, right)?;
        let baseline = listener.levels(SoundSource2d::new(self.source, self.range, self.base)?)?;
        let dx = self.source[0] - self.listener[0];
        let dy = self.source[1] - self.listener[1];
        let distance = dx.hypot(dy);
        let t = (1.0 - distance / self.range).clamp(0.0, 1.0);
        let gain = match self.curve {
            Curve::Linear => baseline.gain,
            Curve::Squared => self.base * (t * t) as f32,
            Curve::Smoothstep => self.base * (t * t * (3.0 - 2.0 * t)) as f32,
        } * self.voice_gain;
        let pan = self.manual_pan.unwrap_or_else(|| {
            let projection = dx * right[0] + dy * right[1];
            let pan = match self.pan {
                PanModel::Range => return baseline.pan,
                PanModel::Direction if distance == 0.0 => 0.0,
                PanModel::Direction => projection / distance,
                PanModel::Near => projection / distance.max(self.near),
            };
            pan.clamp(-1.0, 1.0) as f32
        });
        Ok((distance, SpatialLevels { gain, pan }))
    }

    pub fn move_listener(&mut self, input: &InputState, seconds: f64) {
        move_point(
            &mut self.listener,
            input,
            [Key::A, Key::D, Key::S, Key::W],
            seconds,
        );
        self.angle = (self.angle + 2.0 * seconds * axis(input, Key::Q, Key::E))
            .rem_euclid(std::f64::consts::TAU);
    }

    pub fn controls(&mut self, input: &InputState, seconds: f64) {
        self.move_listener(input, seconds);
        if input.is_key_pressed(Key::Tab) {
            self.orbit = if self.orbit.is_some() {
                None
            } else {
                Some(0.0)
            };
        }
        if let Some(angle) = &mut self.orbit {
            *angle = (*angle + 0.7 * seconds).rem_euclid(std::f64::consts::TAU);
            self.source = [
                self.listener[0] + 2.0 * angle.cos(),
                self.listener[1] + 2.0 * angle.sin(),
            ];
        } else {
            move_point(
                &mut self.source,
                input,
                [
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowDown,
                    Key::ArrowUp,
                ],
                seconds,
            );
        }
        let pressed = |key| input.is_key_pressed(key);
        if pressed(Key::V) {
            self.pan = match self.pan {
                PanModel::Range => PanModel::Direction,
                PanModel::Direction => PanModel::Near,
                PanModel::Near => PanModel::Range,
            };
            self.manual_pan = None;
            println!("Lab pan model {:?}", self.pan);
        }
        if pressed(Key::C) {
            self.curve = match self.curve {
                Curve::Linear => Curve::Squared,
                Curve::Squared => Curve::Smoothstep,
                Curve::Smoothstep => Curve::Linear,
            };
            println!("Lab attenuation {:?}", self.curve);
        }
        let delta = |minus, plus| change(input, minus, plus);
        self.range = (self.range + f64::from(delta(Key::Z, Key::U))).clamp(1.0, 14.0);
        self.near = (self.near + 0.5 * f64::from(delta(Key::Digit5, Key::Digit6))).clamp(0.5, 8.0);
        self.base = (self.base + 0.1 * delta(Key::F, Key::G)).clamp(0.0, 1.0);
        self.voice_gain = (self.voice_gain + 0.1 * delta(Key::T, Key::Y)).clamp(0.0, 1.0);
        self.rate = (self.rate + 0.125 * f64::from(delta(Key::I, Key::O))).clamp(0.5, 2.0);
        for (key, pan) in [
            (Key::Digit7, Some(-1.0)),
            (Key::Digit8, Some(0.0)),
            (Key::Digit9, Some(1.0)),
            (Key::Digit0, None),
        ] {
            if pressed(key) {
                self.manual_pan = pan;
            }
        }
    }

    pub fn options(&self, looping: bool) -> PlayOptions {
        let (_, levels) = self.measure().expect("bounded lab spatial values");
        PlayOptions {
            gain: levels.gain,
            pan: levels.pan,
            rate: self.rate,
            looping,
        }
    }

    pub fn transport(&mut self, input: &InputState, audio: &mut AudioSystem, fixture: SoundHandle) {
        if self
            .voice
            .is_some_and(|voice| audio.voice_state(voice).is_err())
        {
            self.voice = None;
        }
        if input.is_key_pressed(Key::L) {
            if let Some(voice) = self.voice {
                self.looping = !self.looping;
                let _ = audio.set_looping(voice, self.looping);
                println!("Lab spatial looping={}", self.looping);
            } else {
                match audio.play(fixture, self.options(true)) {
                    Ok(voice) => {
                        self.voice = Some(voice);
                        self.looping = true;
                        self.applied = None;
                        println!("Lab spatial loop admitted");
                    }
                    Err(error) => println!("Lab spatial loop rejected | {error}"),
                }
            }
        }
        if let Some(voice) = self.voice {
            let (_, levels) = self.measure().expect("bounded lab spatial values");
            if self.applied != Some(levels) {
                let _ = audio.set_gain(voice, levels.gain);
                let _ = audio.set_pan(voice, levels.pan);
                self.applied = Some(levels);
            }
            if input.is_key_pressed(Key::I) || input.is_key_pressed(Key::O) {
                let _ = audio.set_rate(voice, self.rate);
            }
            if input.is_key_pressed(Key::P)
                && let Ok(state) = audio.voice_state(voice)
            {
                let _ = audio.set_paused(voice, !state.pause_requested);
                println!("Lab spatial pause requested={}", !state.pause_requested);
            }
        }
    }

    pub fn stop(&mut self, audio: &mut AudioSystem) {
        if let Some(voice) = self.voice.take() {
            let _ = audio.stop(voice);
        }
        self.applied = None;
    }

    pub fn observed(&self, audio: &mut AudioSystem) -> Option<VoiceState> {
        audio.voice_state(self.voice?).ok()
    }

    pub fn report(&self, observed: Option<VoiceState>) {
        let (distance, levels) = self.measure().expect("bounded lab spatial values");
        println!(
            "Lab spatial | listener={:?} emitter={:?} distance={distance:.3} range={:.1} near={:.1} model={:?} curve={:?} manual={:?} base={:.2} voice_scale={:.2} rate={:.3} target_gain={:.3} target_pan={:.3} observed={observed:?}",
            self.listener,
            self.source,
            self.range,
            self.near,
            self.pan,
            self.curve,
            self.manual_pan,
            self.base,
            self.voice_gain,
            self.rate,
            levels.gain,
            levels.pan
        );
    }

    pub fn draw_listener(&self, screen: Screen, draw: &mut Draw2d) {
        let [x, y] = screen.project(self.listener);
        let [rx, ry] = self.right();
        draw.fill_triangle(
            [x, y - 12.0],
            [x - 11.0, y + 8.0],
            [x + 11.0, y + 8.0],
            blue(),
        );
        draw.draw_line(
            [x, y],
            [x + rx as f32 * 30.0, y - ry as f32 * 30.0],
            3.0,
            blue(),
        );
    }

    pub fn draw(&self, screen: Screen, draw: &mut Draw2d) {
        self.draw_listener(screen, draw);
        let [x, y] = screen.project(self.source);
        let (_, levels) = self.measure().expect("bounded lab spatial values");
        let color = if levels.gain > 0.0 { gold() } else { neutral() };
        draw.stroke_circle(x, y, self.range as f32 * screen.scale, 2.0, neutral());
        draw.fill_triangle([x - 12.0, y], [x, y - 12.0], [x + 12.0, y], color);
        draw.fill_triangle([x - 12.0, y], [x + 12.0, y], [x, y + 12.0], color);
        draw.fill_rectangle(18.0, 110.0, 120.0 * levels.gain, 8.0, gold());
        draw.draw_line([18.0, 133.0], [138.0, 133.0], 2.0, neutral());
        draw.fill_rectangle(76.0, 128.0, 4.0, 10.0, neutral());
        draw.fill_circle(78.0 + 60.0 * levels.pan, 133.0, 4.0, gold());
    }
}

#[cfg(test)]
mod tests;
