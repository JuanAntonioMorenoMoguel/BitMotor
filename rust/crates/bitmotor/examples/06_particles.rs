//! 06_Particles: styles of particles on the CPU, with the lighting of 05.
//! - A brazier burns in the middle: fire (Glow layer, it shines), smoke and embers that fall with gravity.
//! - Click (or Space) for a burst of sparks where the mouse is; with `--frames N` they go off by themselves.
//! - Coins rain from the top as sprites from the atlas, spinning, with drag.
//! - The title shows how many particles are alive. F12 saves a screenshot.
use bitmotor::input::{self, Key, MouseButton};
use bitmotor::math::{PI, TAU};
use bitmotor::prelude::*;
use bitmotor::render::sprite::draw;
use bitmotor::render::{light, lighting, Atlas, Light2D, ParticleStyle, Particles, ScreenEffects};
use bitmotor::time::Timer;

const BRAZIER: Vec2 = vec2(160.0, 130.0);

struct ParticlesExample {
    atlas: Atlas,
    particles: Particles,
    random: Random,
    fire: ParticleStyle,
    smoke: ParticleStyle,
    embers: ParticleStyle,
    sparks: ParticleStyle,
    coins: ParticleStyle,
    camera: Camera2D,
    title_timer: Timer,
    time: f32,
    last_time: f32,
    auto_play: bool,
}

impl Game for ParticlesExample {
    fn start(&mut self) {
        self.atlas = Atlas::load("04_Sprites/Assets/atlas.json");
        self.auto_play = bitmotor::args::has("--frames");
        self.camera.position = screen::center();
        lighting::enable(true);
        lighting::set_ambient(Color::hex(0x20243A));
        lighting::set_bloom(0.8, 0.8);
        light::set_effects(ScreenEffects { vignette: 0.35, ..Default::default() });

        // Fire: short-lived, rising, from yellow to a transparent red, added on top (Glow).
        self.fire = ParticleStyle {
            region: self.atlas.sprite("glow"),
            life: (0.4, 0.8).into(),
            speed: (20.0, 45.0).into(),
            spread: 0.6,
            gravity: vec2(0.0, -30.0),
            start_size: (0.5, 0.9).into(),
            end_size: 0.1,
            start_color: Color::hex(0xFFD060),
            end_color: Color::hex(0xFF3010).with_alpha(0.0),
            layer: Layer::Glow,
            ..Default::default()
        };
        // Smoke: slow, big and dark, over the world.
        self.smoke = ParticleStyle {
            life: (1.5, 2.5).into(),
            speed: (8.0, 20.0).into(),
            spread: 0.8,
            gravity: vec2(6.0, -4.0),
            drag: 0.3,
            start_size: (3.0, 4.0).into(),
            end_size: 9.0,
            start_color: Color::hex(0x404048).with_alpha(0.5),
            end_color: Color::hex(0x202028).with_alpha(0.0),
            layer: Layer::Overlay,
            ..Default::default()
        };
        // Embers: tiny, thrown up, falling back.
        self.embers = ParticleStyle {
            life: (0.8, 1.4).into(),
            speed: (40.0, 80.0).into(),
            spread: 1.2,
            gravity: vec2(0.0, 140.0),
            start_size: 1.0.into(),
            end_size: 1.0,
            start_color: Color::hex(0xFFB040),
            end_color: Color::hex(0xFF4000).with_alpha(0.0),
            layer: Layer::Glow,
            ..Default::default()
        };
        // Sparks: a burst in every direction that slows down.
        self.sparks = ParticleStyle {
            life: (0.3, 0.7).into(),
            speed: (60.0, 160.0).into(),
            spread: TAU,
            drag: 4.0,
            start_size: (1.0, 2.0).into(),
            end_size: 0.0,
            start_color: colors::WHITE,
            end_color: Color::hex(0x60A0FF).with_alpha(0.0),
            layer: Layer::Glow,
            ..Default::default()
        };
        // Coins: atlas sprites falling and spinning.
        self.coins = ParticleStyle {
            region: self.atlas.sprite("coin_0"),
            life: 3.0.into(),
            speed: (5.0, 20.0).into(),
            direction: PI / 2.0,
            spread: 0.5,
            gravity: vec2(0.0, 40.0),
            drag: 0.5,
            start_size: 1.0.into(),
            end_size: 1.0,
            end_color: colors::WHITE.with_alpha(0.0),
            spin: (-4.0, 4.0).into(),
            random_angle: true,
            depth: 1000.0,
            ..Default::default()
        };
    }

    fn update(&mut self) {
        if input::key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        if input::key_pressed(Key::F11) {
            window::toggle_fullscreen();
        }
        if input::key_pressed(Key::F12) {
            screen::screenshot(None);
        }
        self.last_time = self.time;
        self.time += time::delta();

        let r = &mut self.random;
        self.particles.emit(&self.fire, BRAZIER + vec2(r.range(-5.0, 5.0), -4.0), 3);
        if r.chance(0.3) {
            self.particles.emit(&self.smoke, BRAZIER + vec2(0.0, -20.0), 1);
        }
        if r.chance(0.15) {
            self.particles.emit(&self.embers, BRAZIER + vec2(0.0, -6.0), 2);
        }
        if r.chance(0.05) {
            let x = r.range(10.0, 310.0);
            self.particles.emit(&self.coins, vec2(x, -6.0), 1);
        }

        let demo_burst = self.auto_play && (self.time / 0.7).floor() != (self.last_time / 0.7).floor();
        if input::mouse_pressed(MouseButton::Left) || input::key_pressed(Key::Space) || demo_burst {
            let at = if self.auto_play {
                // In the same order as the C++ example (GCC evaluates these arguments from the right).
                let y = r.range(30.0, 120.0);
                let x = r.range(40.0, 280.0);
                vec2(x, y)
            } else {
                self.camera.to_world(input::mouse())
            };
            self.particles.emit(&self.sparks, at, 40);
            self.camera.add_shake(0.25);
        }
        self.particles.update();
        self.camera.update();

        if self.title_timer.update() {
            window::set_title(&format!("BitMotor 06 - Particles ({} alive)", self.particles.count()));
            self.title_timer.start();
        }
    }

    fn draw(&mut self) {
        screen::clear(colors::BLACK);
        render::set_camera(&self.camera);
        let tile = self.atlas.sprite("tile");
        let mut y = 8.0;
        while y < 180.0 {
            let mut x = 8.0;
            while x < 320.0 {
                draw(&Sprite2D { region: tile.clone(), position: vec2(x, y), depth: -1000.0, ..Default::default() });
                x += 16.0;
            }
            y += 16.0;
        }
        draw(&Sprite2D {
            region: self.atlas.sprite("column"),
            position: BRAZIER + vec2(0.0, 2.0),
            scale: vec2(1.0, 0.5),
            color: Color::hex(0x806050),
            depth: BRAZIER.y,
            ..Default::default()
        });
        let flicker = 1.0 + 0.1 * (self.time * 23.0).sin() + 0.05 * (self.time * 37.0).sin();
        light::draw(&Light2D { position: BRAZIER + vec2(0.0, -12.0), height: 20.0, radius: 150.0 * flicker, color: Color::hex(0xFF9040), intensity: 1.8 });
        self.particles.draw();
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = ParticlesExample {
        atlas: Atlas::default(),
        particles: Particles::new(4096, 42),
        random: Random::new(5),
        fire: ParticleStyle::default(),
        smoke: ParticleStyle::default(),
        embers: ParticleStyle::default(),
        sparks: ParticleStyle::default(),
        coins: ParticleStyle::default(),
        camera: Camera2D::default(),
        title_timer: Timer::new(0.5),
        time: 0.0,
        last_time: 0.0,
        auto_play: false,
    };
    let config = Config { title: "BitMotor 06 - Particles".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
