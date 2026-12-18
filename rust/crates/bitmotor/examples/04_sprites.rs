//! 04_Sprites: an atlas, animations, layers and a camera that follows the player.
//! - WASD, the arrows or the left stick walk the hero around a room bigger than the screen.
//! - World sprites are sorted by depth (the y of their feet): the hero walks in front of and behind the columns.
//! - Animations play as authored in atlas.json: the walk loops and sends "step" events, the chest opens once.
//! - Space shakes the camera and flashes the hero; Q/E turn the camera and Z zooms; F12 saves a screenshot.
//! - The orb glows (Layer::Glow adds light), the coins counter lives in the Hud (fixed on the screen).
//! With `--frames N` the hero walks by itself, so `--frames 240 --screenshot sprites.png` shows something.
use bitmotor::input::{self, Button, Key};
use bitmotor::prelude::*;
use bitmotor::render::sprite::draw;
use bitmotor::render::{Animation, Atlas};

#[derive(Clone, Copy)]
enum Action {
    Left,
    Right,
    Up,
    Down,
    Shake,
}
bitmotor::actions!(Action);

const ROOM_SIZE: Vec2 = vec2(480.0, 288.0);
const CHEST: Vec2 = vec2(360.0, 120.0);
const ORB: Vec2 = vec2(240.0, 200.0);

#[derive(Default)]
struct SpritesExample {
    atlas: Atlas,
    idle: Animation,
    walk: Animation,
    coin: Animation,
    chest_open: Animation,
    orb: Animation,
    camera: Camera2D,
    hero: Vec2,
    facing_left: bool,
    walking: bool,
    auto_walk: bool,
    time: f32,
    last_time: f32,
    chest_time: f32,
    flash: f32,
    steps: i32,
}

impl Game for SpritesExample {
    fn start(&mut self) {
        self.atlas = Atlas::load("04_Sprites/Assets/atlas.json");
        self.idle = self.atlas.animation("hero_idle");
        self.walk = self.atlas.animation("hero_walk");
        self.coin = self.atlas.animation("coin");
        self.chest_open = self.atlas.animation("chest_open");
        self.orb = self.atlas.animation("orb");
        input::bind(Action::Left, "left", &[Key::A.into(), Key::Left.into(), Button::DpadLeft.into(), Button::LeftStickLeft.into()]);
        input::bind(Action::Right, "right", &[Key::D.into(), Key::Right.into(), Button::DpadRight.into(), Button::LeftStickRight.into()]);
        input::bind(Action::Up, "up", &[Key::W.into(), Key::Up.into(), Button::DpadUp.into(), Button::LeftStickUp.into()]);
        input::bind(Action::Down, "down", &[Key::S.into(), Key::Down.into(), Button::DpadDown.into(), Button::LeftStickDown.into()]);
        input::bind(Action::Shake, "shake", &[Key::Space.into(), Button::South.into()]);
        self.auto_walk = bitmotor::args::has("--frames");
        self.camera.position = self.hero;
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
        let dt = time::delta();
        self.last_time = self.time;
        self.time += dt;

        let mut movement = input::axis2(Action::Left, Action::Right, Action::Up, Action::Down);
        if self.auto_walk {
            movement = vec2((self.time * 0.9).cos(), (self.time * 1.3).sin() * 0.8); // a demo walk
        }
        self.hero.x = math::clamp(self.hero.x + movement.x * 70.0 * dt, 16.0, ROOM_SIZE.x - 16.0);
        self.hero.y = math::clamp(self.hero.y + movement.y * 70.0 * dt, 40.0, ROOM_SIZE.y - 8.0);
        self.walking = movement.length() > 0.1;
        if movement.x.abs() > 0.1 {
            self.facing_left = movement.x < 0.0;
        }
        if self.walking && self.walk.fired("step", self.last_time, self.time) {
            self.steps += 1;
        }

        // The chest opens (a one-shot animation) while the hero is near.
        self.chest_time = if self.hero.distance(CHEST) < 40.0 { self.chest_time + dt } else { 0.0 };

        let demo_hit = self.auto_walk && (self.time / 1.5).floor() != (self.last_time / 1.5).floor();
        if input::pressed(Action::Shake) || demo_hit {
            self.camera.add_shake(0.6);
            self.flash = 1.0;
        }
        self.flash = (self.flash - 4.0 * dt).max(0.0);

        // The camera follows smoothly, stays inside the room, and can turn and zoom.
        if input::key_down(Key::Q) {
            self.camera.rotation -= dt;
        }
        if input::key_down(Key::E) {
            self.camera.rotation += dt;
        }
        self.camera.zoom = if input::key_down(Key::Z) { 2.0 } else { 1.0 };
        let half = screen::size() * (0.5 / self.camera.zoom);
        let target = vec2(
            math::clamp(self.hero.x, half.x, ROOM_SIZE.x - half.x),
            math::clamp(self.hero.y - 8.0, half.y, ROOM_SIZE.y - half.y),
        );
        self.camera.position = math::damp(self.camera.position, target, 6.0, dt);
        self.camera.update();
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x1B1F24));
        render::set_camera(&self.camera);

        // Floor tiles in the Background layer: always behind the world.
        let tile = self.atlas.sprite("tile");
        let mut y = 8.0;
        while y < ROOM_SIZE.y {
            let mut x = 8.0;
            while x < ROOM_SIZE.x {
                let flip = (x + y) as i32 % 48 == 0;
                draw(&Sprite2D { region: tile.clone(), position: vec2(x, y), flip, layer: Layer::Background, ..Default::default() });
                x += 16.0;
            }
            y += 16.0;
        }

        // World: everything sorted by the y of its feet.
        let column = self.atlas.sprite("column");
        for at in [vec2(80.0, 90.0), vec2(200.0, 90.0), vec2(320.0, 90.0), vec2(80.0, 230.0), vec2(200.0, 230.0), vec2(320.0, 230.0)] {
            draw(&Sprite2D { region: column.clone(), position: at, depth: at.y, ..Default::default() });
        }
        draw(&Sprite2D { region: self.chest_open.frame(self.chest_time), position: CHEST, depth: CHEST.y, ..Default::default() });
        for i in 0..5 {
            let at = vec2(150.0 + 40.0 * i as f32, 60.0);
            draw(&Sprite2D { region: self.coin.frame(self.time + 0.1 * i as f32), position: at, depth: at.y, ..Default::default() });
        }
        let pulse = 1.0 + 0.15 * (self.time * 4.0).sin();
        draw(&Sprite2D { region: self.orb.frame(self.time), position: ORB, rotation: self.time, depth: ORB.y, ..Default::default() });
        draw(&Sprite2D {
            region: self.atlas.sprite("shadow"),
            position: self.hero + vec2(0.0, 1.0),
            depth: self.hero.y - 0.5,
            ..Default::default()
        });
        let hero = if self.walking { &self.walk } else { &self.idle };
        draw(&Sprite2D {
            region: hero.frame(self.time),
            position: self.hero,
            flip: self.facing_left,
            flash: self.flash,
            depth: self.hero.y,
            ..Default::default()
        });

        // Glow: added on top of the world, it brightens what is under it.
        draw(&Sprite2D {
            region: self.atlas.sprite("glow"),
            position: ORB,
            scale: Vec2::splat(3.0 * pulse),
            color: colors::VIOLET,
            layer: Layer::Glow,
            ..Default::default()
        });

        // Hud: screen pixels, the camera does not move it. One coin per 4 steps walked (up to 12).
        for i in 0..(self.steps / 4).min(12) {
            draw(&Sprite2D { region: self.coin.frame(0.0), position: vec2(8.0 + 10.0 * i as f32, 8.0), layer: Layer::Hud, ..Default::default() });
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = SpritesExample { hero: vec2(120.0, 150.0), ..Default::default() };
    let config = Config { title: "BitMotor 04 - Sprites".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
