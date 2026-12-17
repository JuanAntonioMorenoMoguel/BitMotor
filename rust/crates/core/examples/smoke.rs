//! A quick check of the renderer: sprites in every layer, a light, bloom, a fade and a screenshot.
use bitmotor_core::math::{vec2, Vec2};
use bitmotor_core::render::{lighting, light, sprite, Filter, Layer, Light2D, Sprite2D, Texture};
use bitmotor_core::*;

struct Smoke {
    tile: Texture,
    t: f32,
}

impl Game for Smoke {
    fn update(&mut self) {
        self.t += time::delta();
    }
    fn draw(&mut self) {
        screen::clear(Color::hex(0x202040));
        lighting::enable(true);
        lighting::set_bloom(0.6, 0.8);
        for i in 0..6 {
            sprite::draw(&Sprite2D {
                region: self.tile.full(vec2(8.0, 8.0)),
                position: vec2(40.0 + i as f32 * 40.0, 90.0),
                rotation: if i == 5 { self.t } else { 0.0 },
                scale: Vec2::splat(2.0),
                depth: i as f32,
                ..Default::default()
            });
        }
        sprite::draw(&Sprite2D { region: self.tile.full(Vec2::ZERO), position: vec2(4.0, 4.0), layer: Layer::Hud, color: colors::RED, ..Default::default() });
        sprite::draw(&Sprite2D { region: self.tile.full(vec2(8.0, 8.0)), position: vec2(160.0, 40.0), layer: Layer::Glow, color: colors::AMBER, scale: Vec2::splat(3.0), ..Default::default() });
        light::draw(&Light2D { position: vec2(120.0, 80.0), radius: 120.0, color: colors::WHITE, intensity: 2.0, ..Default::default() });
    }
}

fn main() {
    let mut pixels = Vec::new();
    for y in 0..16 {
        for x in 0..16 {
            let on = (x / 4 + y / 4) % 2 == 0;
            pixels.extend_from_slice(if on { &[255, 255, 255, 255] } else { &[80, 160, 255, 255] });
        }
    }
    let tile = Texture::from_pixels(16, 16, pixels, Filter::Nearest);
    std::process::exit(run(Config { title: "Smoke".into(), width: 320, height: 180, ..Default::default() }, Smoke { tile, t: 0.0 }));
}
