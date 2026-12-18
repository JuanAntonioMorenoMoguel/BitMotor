//! Particles on the CPU: sparks, dust, smoke, blood. A style says how they look and move; a Particles object
//! keeps them, moves them in update and draws them in draw.
//!     let sparks = ParticleStyle { speed: (40.0, 90.0).into(), spread: TAU, gravity: vec2(0.0, 120.0),
//!                                  end_color: colors::RED.with_alpha(0.0), layer: Layer::Glow, ..Default::default() };
//!     particles.emit(&sparks, hit_point, 20);   // in update
//!     particles.update();                       // once per update (uses time::delta: deterministic)
//!     particles.draw();                         // in draw

use super::sprite::{self, Layer, Sprite2D};
use super::texture::{Filter, Region, Texture};
use crate::colors::{self, Color};
use crate::math::{lerp, Random, Vec2, PI, TAU};

/// A range for a random value: each particle gets one in [min, max].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParticleRange {
    pub min: f32,
    pub max: f32,
}
impl From<f32> for ParticleRange {
    fn from(v: f32) -> Self {
        Self { min: v, max: v }
    }
}
impl From<(f32, f32)> for ParticleRange {
    fn from((min, max): (f32, f32)) -> Self {
        Self { min, max }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleStyle {
    /// What each particle draws, centred. Empty: a 1x1 white pixel, so the sizes below are in pixels.
    pub region: Region,
    /// Seconds each particle lives.
    pub life: ParticleRange,
    /// Pixels per second at birth.
    pub speed: ParticleRange,
    /// Radians: the middle of the directions they fly in (-PI/2 is up), and how wide the cone is.
    pub direction: f32,
    pub spread: f32,
    /// Pixels per second squared (gravity, wind) and how much speed they lose per second.
    pub gravity: Vec2,
    pub drag: f32,
    /// Scale of the region at birth and at death (with no region: size in pixels).
    pub start_size: ParticleRange,
    pub end_size: f32,
    /// Colour at birth and at death (the alpha fades too).
    pub start_color: Color,
    pub end_color: Color,
    /// Radians per second, and whether each one starts at a random angle.
    pub spin: ParticleRange,
    pub random_angle: bool,
    /// Where they are drawn (Glow makes them shine) and their depth in the World layer.
    pub layer: Layer,
    pub depth: f32,
}

impl Default for ParticleStyle {
    fn default() -> Self {
        Self {
            region: Region::default(),
            life: (0.4, 0.8).into(),
            speed: (20.0, 60.0).into(),
            direction: -PI / 2.0,
            spread: PI / 2.0,
            gravity: Vec2::ZERO,
            drag: 0.0,
            start_size: (2.0, 3.0).into(),
            end_size: 0.0,
            start_color: colors::WHITE,
            end_color: colors::WHITE.with_alpha(0.0),
            spin: 0.0.into(),
            random_angle: false,
            layer: Layer::World,
            depth: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct Particle {
    position: Vec2,
    velocity: Vec2,
    age: f32,
    life: f32,
    angle: f32,
    spin: f32,
    size: f32,
    style: usize,
}

pub struct Particles {
    alive: Vec<Particle>,
    styles: Vec<ParticleStyle>,
    random: Random,
    max_count: usize,
}

impl Default for Particles {
    fn default() -> Self {
        Self::new(2048, 1)
    }
}

thread_local! {
    static WHITE_PIXEL: Region = Texture::from_pixels(1, 1, vec![255; 4], Filter::Nearest).full(Vec2::ZERO);
}

fn pick(random: &mut Random, range: ParticleRange) -> f32 {
    if range.max > range.min { random.range(range.min, range.max) } else { range.min }
}

impl Particles {
    /// At most `capacity` alive at once (new ones are dropped when full). Same seed, same particles.
    pub fn new(capacity: usize, seed: u64) -> Self {
        let max_count = capacity.max(1);
        Self { alive: Vec::with_capacity(max_count.min(4096)), styles: Vec::new(), random: Random::new(seed), max_count }
    }
    /// Starts `count` particles at `position` (world pixels, or screen pixels in the Hud layer).
    pub fn emit(&mut self, style: &ParticleStyle, position: Vec2, count: usize) {
        if count == 0 || self.alive.len() >= self.max_count {
            return;
        }
        let index = match self.styles.iter().position(|s| s == style) {
            Some(i) => i,
            None => {
                self.styles.push(style.clone());
                self.styles.len() - 1
            }
        };
        for _ in 0..count {
            if self.alive.len() >= self.max_count {
                break;
            }
            let r = &mut self.random;
            let angle = style.direction + (r.unit() - 0.5) * style.spread;
            let velocity = Vec2::from_angle(angle, pick(r, style.speed));
            let life = pick(r, style.life).max(0.001);
            let spin = pick(r, style.spin);
            let start = if style.random_angle { r.range(0.0, TAU) } else { 0.0 };
            let size = pick(r, style.start_size);
            self.alive.push(Particle { position, velocity, age: 0.0, life, angle: start, spin, size, style: index });
        }
    }
    /// Ages and moves them by time::delta; the dead ones go.
    pub fn update(&mut self) {
        let dt = crate::time::delta();
        let mut i = 0;
        while i < self.alive.len() {
            let p = &mut self.alive[i];
            p.age += dt;
            if p.age >= p.life {
                self.alive.swap_remove(i);
                continue;
            }
            let style = &self.styles[p.style];
            p.velocity += style.gravity * dt;
            if style.drag > 0.0 {
                p.velocity = p.velocity * (1.0 - style.drag * dt).max(0.0);
            }
            p.position += p.velocity * dt;
            p.angle += p.spin * dt;
            i += 1;
        }
        if self.alive.is_empty() {
            self.styles.clear();
        }
    }
    /// Queues them for this frame.
    pub fn draw(&self) {
        for p in &self.alive {
            let style = &self.styles[p.style];
            let t = p.age / p.life;
            let size = lerp(p.size, style.end_size, t);
            if size <= 0.0 {
                continue;
            }
            let region = if style.region.is_some() { style.region.clone() } else { WHITE_PIXEL.with(Region::clone) };
            sprite::draw(&Sprite2D {
                region,
                position: p.position,
                rotation: p.angle,
                scale: Vec2::splat(size),
                origin: Some(Vec2::splat(0.5)),
                color: style.start_color.lerp(style.end_color, t),
                layer: style.layer,
                depth: style.depth,
                ..Default::default()
            });
        }
    }
    pub fn clear(&mut self) {
        self.alive.clear();
        self.styles.clear();
    }
    pub fn count(&self) -> usize {
        self.alive.len()
    }
    pub fn capacity(&self) -> usize {
        self.max_count
    }
}
