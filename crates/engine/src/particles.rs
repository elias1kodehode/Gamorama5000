//! Lightweight, deterministic 2D particle burst system.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;

use crate::presentation::DrawLayer2d;
use crate::{Color, Draw2d};

/// Visual shape for each particle in a burst.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParticleShape {
    #[default]
    Circle,
    Square,
}

/// Configuration describing one radial or directional burst of 2D particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleBurstConfig {
    pub count: u32,
    pub speed_min: f64,
    pub speed_max: f64,
    pub angle_min: f64,
    pub angle_max: f64,
    pub lifetime_min: f64,
    pub lifetime_max: f64,
    pub size_start: f64,
    pub size_end: f64,
    pub color_start: Color,
    pub color_end: Color,
    pub gravity: [f64; 2],
    pub drag: f64,
    pub shape: ParticleShape,
}

impl Default for ParticleBurstConfig {
    fn default() -> Self {
        Self {
            count: 16,
            speed_min: 40.0,
            speed_max: 140.0,
            angle_min: 0.0,
            angle_max: TAU,
            lifetime_min: 0.25,
            lifetime_max: 0.55,
            size_start: 4.0,
            size_end: 0.5,
            color_start: Color::WHITE,
            color_end: Color::WHITE.with_alpha(0.0),
            gravity: [0.0, 0.0],
            drag: 2.0,
            shape: ParticleShape::Circle,
        }
    }
}

impl ParticleBurstConfig {
    /// Crisp fast-moving sparks tinted with `color`.
    pub fn sparks(color: Color) -> Self {
        Self {
            count: 14,
            speed_min: 90.0,
            speed_max: 260.0,
            angle_min: 0.0,
            angle_max: TAU,
            lifetime_min: 0.14,
            lifetime_max: 0.32,
            size_start: 3.5,
            size_end: 0.5,
            color_start: color,
            color_end: color.with_alpha(0.0),
            gravity: [0.0, 0.0],
            drag: 3.5,
            shape: ParticleShape::Square,
        }
    }

    /// Radial warm fiery explosion burst.
    pub fn explosion() -> Self {
        Self {
            count: 28,
            speed_min: 50.0,
            speed_max: 220.0,
            angle_min: 0.0,
            angle_max: TAU,
            lifetime_min: 0.25,
            lifetime_max: 0.65,
            size_start: 7.0,
            size_end: 1.0,
            color_start: Color::rgba(1.0, 0.72, 0.18, 1.0),
            color_end: Color::rgba(0.6, 0.1, 0.05, 0.0),
            gravity: [0.0, 0.0],
            drag: 2.8,
            shape: ParticleShape::Circle,
        }
    }

    /// Soft expanding dust/smoke puff tinted with `color`.
    pub fn puff(color: Color) -> Self {
        Self {
            count: 10,
            speed_min: 15.0,
            speed_max: 65.0,
            angle_min: 0.0,
            angle_max: TAU,
            lifetime_min: 0.30,
            lifetime_max: 0.60,
            size_start: 5.0,
            size_end: 11.0,
            color_start: color.with_alpha(0.75),
            color_end: color.with_alpha(0.0),
            gravity: [0.0, 0.0],
            drag: 4.0,
            shape: ParticleShape::Circle,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    position: [f64; 2],
    velocity: [f64; 2],
    gravity: [f64; 2],
    drag: f64,
    age: f64,
    lifetime: f64,
    size_start: f64,
    size_end: f64,
    color_start: [f32; 4],
    color_end: [f32; 4],
    shape: ParticleShape,
}

/// Bounded, deterministic 2D particle burst pool.
#[derive(Clone, Debug)]
pub struct ParticleSystem2d {
    particles: Vec<Particle>,
    max_particles: usize,
    rng_state: u64,
}

impl ParticleSystem2d {
    /// Creates an empty particle system capped at `max_particles` live
    /// particles, seeded deterministically with `seed`.
    pub fn new(max_particles: usize, seed: u64) -> Self {
        Self {
            particles: Vec::with_capacity(max_particles.min(256)),
            max_particles,
            rng_state: seed ^ 0xA076_1D64_78BD_642F,
        }
    }

    /// Emits up to `config.count` particles at `origin`, clamped to remaining
    /// capacity (`capacity() - active_count()`).
    pub fn emit_burst(&mut self, origin: [f64; 2], config: &ParticleBurstConfig) {
        if !origin[0].is_finite() || !origin[1].is_finite() {
            return;
        }
        let available = self.max_particles.saturating_sub(self.particles.len());
        let to_spawn = (config.count as usize).min(available);
        if to_spawn == 0 {
            return;
        }
        let (speed_lo, speed_hi) = sanitize_range(config.speed_min, config.speed_max, 0.0);
        let (angle_lo, angle_hi) = sanitize_range(config.angle_min, config.angle_max, 0.0);
        let (life_lo, life_hi) = sanitize_range(config.lifetime_min, config.lifetime_max, 0.01);
        let life_lo = life_lo.max(1e-4);
        let life_hi = life_hi.max(life_lo);
        let size_start = sanitize_nonneg(config.size_start);
        let size_end = sanitize_nonneg(config.size_end);
        let gravity = [
            if config.gravity[0].is_finite() {
                config.gravity[0]
            } else {
                0.0
            },
            if config.gravity[1].is_finite() {
                config.gravity[1]
            } else {
                0.0
            },
        ];
        let drag = if config.drag.is_finite() && config.drag > 0.0 {
            config.drag
        } else {
            0.0
        };

        for _ in 0..to_spawn {
            let angle = lerp(angle_lo, angle_hi, self.next_unit());
            let speed = lerp(speed_lo, speed_hi, self.next_unit());
            let lifetime = lerp(life_lo, life_hi, self.next_unit());
            let (sin, cos) = angle.sin_cos();
            self.particles.push(Particle {
                position: origin,
                velocity: [cos * speed, sin * speed],
                gravity,
                drag,
                age: 0.0,
                lifetime,
                size_start,
                size_end,
                color_start: config.color_start.components(),
                color_end: config.color_end.components(),
                shape: config.shape,
            });
        }
    }

    /// Advances all live particles by `dt_seconds` and expires finished ones.
    pub fn update(&mut self, dt_seconds: f64) {
        if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return;
        }
        let mut i = 0;
        while i < self.particles.len() {
            let p = &mut self.particles[i];
            p.age += dt_seconds;
            if p.age >= p.lifetime {
                self.particles.swap_remove(i);
                continue;
            }
            p.velocity[0] += p.gravity[0] * dt_seconds;
            p.velocity[1] += p.gravity[1] * dt_seconds;
            if p.drag > 0.0 {
                let damp = (-p.drag * dt_seconds).exp();
                p.velocity[0] *= damp;
                p.velocity[1] *= damp;
            }
            p.position[0] += p.velocity[0] * dt_seconds;
            p.position[1] += p.velocity[1] * dt_seconds;
            i += 1;
        }
    }

    /// Draws all live particles onto a configured [`DrawLayer2d`] (`frame.world()` or `frame.overlay()`).
    pub fn draw(&self, layer: &mut DrawLayer2d<'_>) {
        for p in &self.particles {
            let (size, color) = sample_particle(p);
            if size <= 0.0 || color.a() <= 0.0 {
                continue;
            }
            let x = p.position[0] as f32;
            let y = p.position[1] as f32;
            match p.shape {
                ParticleShape::Circle => layer.fill_circle(x, y, size * 0.5, color),
                ParticleShape::Square => {
                    let half = size * 0.5;
                    layer.fill_rectangle(x - half, y - half, size, size, color);
                }
            }
        }
    }

    /// Draws all live particles onto a legacy [`Draw2d`] canvas.
    pub fn draw_legacy(&self, draw: &mut Draw2d) {
        for p in &self.particles {
            let (size, color) = sample_particle(p);
            if size <= 0.0 || color.a() <= 0.0 {
                continue;
            }
            let x = p.position[0] as f32;
            let y = p.position[1] as f32;
            match p.shape {
                ParticleShape::Circle => draw.fill_circle(x, y, size * 0.5, color),
                ParticleShape::Square => {
                    let half = size * 0.5;
                    draw.fill_rectangle(x - half, y - half, size, size, color);
                }
            }
        }
    }

    /// Returns the number of currently live particles.
    pub fn active_count(&self) -> usize {
        self.particles.len()
    }

    /// Returns the configured maximum number of live particles.
    pub const fn capacity(&self) -> usize {
        self.max_particles
    }

    /// Removes all currently live particles.
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    fn next_unit(&mut self) -> f64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

fn sample_particle(p: &Particle) -> (f32, Color) {
    let t = (p.age / p.lifetime).clamp(0.0, 1.0);
    let size = lerp(p.size_start, p.size_end, t) as f32;
    let tf = t as f32;
    let c0 = p.color_start;
    let c1 = p.color_end;
    let color = Color::rgba(
        c0[0] + (c1[0] - c0[0]) * tf,
        c0[1] + (c1[1] - c0[1]) * tf,
        c0[2] + (c1[2] - c0[2]) * tf,
        c0[3] + (c1[3] - c0[3]) * tf,
    );
    (size, color)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn sanitize_nonneg(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

fn sanitize_range(a: f64, b: f64, fallback: f64) -> (f64, f64) {
    let a = if a.is_finite() { a } else { fallback };
    let b = if b.is_finite() { b } else { a };
    if a <= b { (a, b) } else { (b, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_system_respects_capacity_determinism_expiration_and_clear() {
        let cfg = ParticleBurstConfig {
            count: 20,
            lifetime_min: 0.2,
            lifetime_max: 0.4,
            ..ParticleBurstConfig::explosion()
        };

        let mut a = ParticleSystem2d::new(12, 42);
        let mut b = ParticleSystem2d::new(12, 42);
        a.emit_burst([10.0, -5.0], &cfg);
        b.emit_burst([10.0, -5.0], &cfg);
        assert_eq!(a.capacity(), 12);
        assert_eq!(a.active_count(), 12);
        assert_eq!(b.active_count(), 12);

        for _ in 0..6 {
            a.update(1.0 / 60.0);
            b.update(1.0 / 60.0);
        }
        assert_eq!(a.particles.len(), b.particles.len());
        for (pa, pb) in a.particles.iter().zip(&b.particles) {
            assert_eq!(pa.position.map(f64::to_bits), pb.position.map(f64::to_bits));
            assert_eq!(pa.velocity.map(f64::to_bits), pb.velocity.map(f64::to_bits));
            assert_eq!(sample_particle(pa), sample_particle(pb));
        }

        // Advance past max lifetime -> all particles expire.
        for _ in 0..30 {
            a.update(1.0 / 60.0);
        }
        assert_eq!(a.active_count(), 0);

        // Clear removes active particles immediately.
        b.clear();
        assert_eq!(b.active_count(), 0);
    }
}
