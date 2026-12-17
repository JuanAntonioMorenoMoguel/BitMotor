//! 05_Lighting: 2D lights with normal maps, glow, bloom and the screen effects, in a dark room.
//! - The hero carries a flickering torch; three coloured wisps circle the room.
//! - The atlas has a normal map (atlas_n.png): edges catch the light, the orbs glow by themselves.
//! - Space: a hit (camera shake + a screen flash, which the player can turn off in the settings).
//! - L: lighting on/off. B: bloom on/off. T: smooth or stepped light. V: screen effects on/off.
//! - WASD / arrows / left stick walk. F12 saves a screenshot. With `--frames N` the hero walks by itself.
//! It reuses the atlas of 04_Sprites.
use bitmotor::input::{self, Button, Key};
use bitmotor::math::TAU;
use bitmotor::prelude::*;
use bitmotor::render::sprite::draw;
use bitmotor::render::{light, lighting, Animation, Atlas, Light2D, ScreenEffects};

#[derive(Clone, Copy)]
enum Action {
    Left,
    Right,
    Up,
    Down,
    Hit,
}
bitmotor::actions!(Action);

const ROOM_SIZE: Vec2 = vec2(320.0, 180.0);
const EFFECTS: ScreenEffects = ScreenEffects { vignette: 0.4, grain: 0.03, aberration: 0.6, saturation: 1.0 };

struct LightingExample {
    atlas: Atlas,
    idle: Animation,
    walk: Animation,
    orb: Animation,
    camera: Camera2D,
    random: Random,
    hero: Vec2,
    facing_left: bool,
    walking: bool,
    auto_walk: bool,
    effects_on: bool,
    time: f32,
    last_time: f32,
    flicker: f32,
}

impl LightingExample {
    fn wisp(&self, i: usize) -> Vec2 {
        let angle = self.time * 0.6 + i as f32 * TAU / 3.0;
        ROOM_SIZE * 0.5 + vec2(angle.cos() * 110.0, angle.sin() * 55.0)
    }
}

impl Game for LightingExample {
    fn start(&mut self) {
        self.atlas = Atlas::load("04_Sprites/Assets/atlas.json");
        self.idle = self.atlas.animation("hero_idle");
        self.walk = self.atlas.animation("hero_walk");
        self.orb = self.atlas.animation("orb");
        input::bind(Action::Left, "left", &[Key::A.into(), Key::Left.into(), Button::DpadLeft.into(), Button::LeftStickLeft.into()]);
        input::bind(Action::Right, "right", &[Key::D.into(), Key::Right.into(), Button::DpadRight.into(), Button::LeftStickRight.into()]);
        input::bind(Action::Up, "up", &[Key::W.into(), Key::Up.into(), Button::DpadUp.into(), Button::LeftStickUp.into()]);
        input::bind(Action::Down, "down", &[Key::S.into(), Key::Down.into(), Button::DpadDown.into(), Button::LeftStickDown.into()]);
        input::bind(Action::Hit, "hit", &[Key::Space.into(), Button::South.into()]);
        self.auto_walk = bitmotor::args::has("--frames");
        self.camera.position = ROOM_SIZE * 0.5;

        // The look: a dark blue room, banded light (pixel art), bloom on the bright parts and a vignette.
        lighting::enable(true);
        lighting::set_ambient(Color::hex(0x1A2038));
        lighting::set_stepped(true);
        lighting::set_bloom(0.7, 0.8);
        light::set_effects(EFFECTS);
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
        if input::key_pressed(Key::L) {
            lighting::enable(!lighting::enabled());
        }
        if input::key_pressed(Key::B) {
            lighting::set_bloom(if lighting::bloom() > 0.0 { 0.0 } else { 0.7 }, 0.8);
        }
        if input::key_pressed(Key::T) {
            lighting::set_stepped(!lighting::stepped());
        }
        if input::key_pressed(Key::V) {
            self.effects_on = !self.effects_on;
            light::set_effects(if self.effects_on { EFFECTS } else { ScreenEffects::default() });
        }
        let dt = time::delta();
        self.last_time = self.time;
        self.time += dt;

        let mut movement = input::axis2(Action::Left, Action::Right, Action::Up, Action::Down);
        if self.auto_walk {
            movement = vec2((self.time * 0.8).cos(), (self.time * 1.1).sin() * 0.7);
        }
        self.hero.x = math::clamp(self.hero.x + movement.x * 60.0 * dt, 16.0, ROOM_SIZE.x - 16.0);
        self.hero.y = math::clamp(self.hero.y + movement.y * 60.0 * dt, 30.0, ROOM_SIZE.y - 8.0);
        self.walking = movement.length() > 0.1;
        if movement.x.abs() > 0.1 {
            self.facing_left = movement.x < 0.0;
        }

        // A torch flickers: a few random steps per second, smoothed.
        let target = self.random.range(0.75, 1.1);
        self.flicker = math::damp(self.flicker, target, 12.0, dt);

        let demo_hit = self.auto_walk && (self.time / 2.0).floor() != (self.last_time / 2.0).floor();
        if input::pressed(Action::Hit) || demo_hit {
            self.camera.add_shake(0.5);
            light::flash(Color::hex(0xFFE0C0), 0.12);
        }
        self.camera.update();
    }

    fn draw(&mut self) {
        screen::clear(colors::BLACK);
        render::set_camera(&self.camera);

        // The floor and the columns are World sprites: they are lit.
        let tile = self.atlas.sprite("tile");
        let mut y = 8.0;
        while y < ROOM_SIZE.y {
            let mut x = 8.0;
            while x < ROOM_SIZE.x {
                draw(&Sprite2D { region: tile.clone(), position: vec2(x, y), depth: -1000.0, ..Default::default() });
                x += 16.0;
            }
            y += 16.0;
        }
        let column = self.atlas.sprite("column");
        for at in [vec2(60.0, 60.0), vec2(260.0, 60.0), vec2(60.0, 150.0), vec2(260.0, 150.0), vec2(160.0, 40.0)] {
            draw(&Sprite2D { region: column.clone(), position: at, depth: at.y, ..Default::default() });
        }

        draw(&Sprite2D { region: self.atlas.sprite("shadow"), position: self.hero + vec2(0.0, 1.0), depth: self.hero.y - 0.5, ..Default::default() });
        let hero = if self.walking { &self.walk } else { &self.idle };
        draw(&Sprite2D { region: hero.frame(self.time), position: self.hero, flip: self.facing_left, depth: self.hero.y, ..Default::default() });

        // The torch, a little in front of the hero and above the floor.
        let torch = self.hero + vec2(if self.facing_left { -5.0 } else { 5.0 }, -9.0);
        light::draw(&Light2D { position: torch, height: 18.0, radius: 110.0 * self.flicker, color: Color::hex(0xFFB060), intensity: 1.6 * self.flicker });
        draw(&Sprite2D {
            region: self.atlas.sprite("glow"),
            position: torch,
            scale: Vec2::splat(1.2),
            color: Color::hex(0xFFB060).with_alpha(0.8),
            layer: Layer::Glow,
            ..Default::default()
        });

        // Three wisps: an emissive orb (it glows in the normal map), its light and a halo in the Glow layer.
        let colours = [Color::hex(0x60A0FF), Color::hex(0xFF5080), Color::hex(0x70FF90)];
        for (i, colour) in colours.into_iter().enumerate() {
            let at = self.wisp(i);
            draw(&Sprite2D { region: self.orb.frame(self.time + i as f32), position: at, scale: Vec2::splat(0.6), color: colour, depth: at.y + 20.0, ..Default::default() });
            light::draw(&Light2D { position: at, height: 30.0, radius: 80.0, color: colour, intensity: 1.2 });
            draw(&Sprite2D { region: self.atlas.sprite("glow"), position: at, scale: Vec2::splat(2.5), color: colour.with_alpha(0.5), layer: Layer::Glow, ..Default::default() });
        }

        // The Hud is never lit, never blurred by the effects and stays over the flash.
        let coin = self.atlas.sprite("coin_0");
        for i in 0..3 {
            draw(&Sprite2D { region: coin.clone(), position: vec2(10.0 + 10.0 * i as f32, 10.0), layer: Layer::Hud, ..Default::default() });
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = LightingExample {
        atlas: Atlas::default(),
        idle: Animation::default(),
        walk: Animation::default(),
        orb: Animation::default(),
        camera: Camera2D::default(),
        random: Random::new(7),
        hero: vec2(160.0, 110.0),
        facing_left: false,
        walking: false,
        auto_walk: false,
        effects_on: true,
        time: 0.0,
        last_time: 0.0,
        flicker: 1.0,
    };
    let config = Config { title: "BitMotor 05 - Lighting".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
