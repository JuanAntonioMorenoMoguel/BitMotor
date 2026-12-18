//! 13_Extras: TrueType fonts, a RenderTexture, a dropdown, a text field and the wipe and slide transitions.
//! - Type your name in the box (click it, or move the focus onto it and press Enter), choose a transition
//!   and a side in the dropdowns and press "Go": the greeting comes in with that transition, and "Back" (or
//!   Esc) returns the same way.
//! - The spinning badge on the right is drawn into a 64x64 RenderTexture each frame, then shown twice: at
//!   its size and enlarged and turned, like any other texture.
//! - Titles use Press Start 2P (assets/fonts, SIL Open Font License), loaded with Font::load at 8 pixels.
//! F12: screenshot. Esc on the first screen quits (unless you are typing).
use std::cell::RefCell;

use bitmotor::input::{self, Key};
use bitmotor::prelude::*;
use bitmotor::render::sprite::draw;
use bitmotor::render::{Filter, RenderTexture};
use bitmotor::scenes::{Scene, SceneContext, Side, Transition};
use bitmotor::text::TtfOptions;
use bitmotor::ui::{Nav, TextFieldOptions};

/// What the two screens share.
struct Profile {
    name: String,
    look: usize,    // Fade, Wipe, Slide
    towards: usize, // Left, Right, Up, Down
    title: Font,
    badge: RenderTexture,
}

thread_local! {
    static SHARED: RefCell<Profile> = RefCell::new(Profile {
        name: "Ñenjis".into(),
        look: 2,
        towards: 0,
        title: Font::default(),
        badge: RenderTexture::default(),
    });
}

fn shared<R>(f: impl FnOnce(&mut Profile) -> R) -> R {
    SHARED.with(|s| f(&mut s.borrow_mut()))
}

fn chosen() -> Transition {
    shared(|p| {
        let side = [Side::Left, Side::Right, Side::Up, Side::Down][p.towards];
        match p.look {
            0 => Transition::fade(0.6, colors::BLACK),
            1 => Transition::wipe(0.7, side, Color::hex(0x203050)),
            _ => Transition::slide(0.45, side),
        }
    })
}

fn title_style(color: Color) -> TextStyle {
    TextStyle { font: shared(|p| p.title.clone()), color, shadow: colors::BLACK, ..Default::default() }
}

/// The badge: shapes and text drawn into the RenderTexture, in its own 64x64 pixels.
fn draw_badge() {
    let t = time::real_total() as f32;
    let (badge, name, title) = shared(|p| (p.badge.clone(), p.name.clone(), p.title.clone()));
    badge.begin(Color::hex(0x10141C));
    ui::circle(vec2(32.0, 32.0), 28.0, Color::hex(0x34405A), Layer::Hud, 0.0);
    let dots = [colors::RED, colors::ORANGE, colors::GOLD, colors::LIME, colors::SKY_BLUE, colors::VIOLET];
    for (i, dot) in dots.into_iter().enumerate() {
        let angle = t * 1.5 + i as f32 * 1.047;
        ui::circle(vec2(32.0, 32.0) + vec2(angle.cos(), angle.sin()) * 18.0, 5.0, dot, Layer::Hud, 0.0);
    }
    let initial: String = name.chars().next().map_or("?".into(), String::from);
    text::draw(&initial, vec2(32.0, 29.0), &TextStyle { font: title, align: Align::Center, shadow: colors::BLACK, ..Default::default() });
    badge.end();
}

fn badge_sprite(position: Vec2) -> Sprite2D {
    Sprite2D { region: shared(|p| p.badge.full(Vec2::ZERO)), position, layer: Layer::Hud, ..Default::default() }
}

struct Greeting;

impl Scene for Greeting {
    fn draw(&mut self, _s: &mut SceneContext) {
        screen::clear(Color::hex(0x183048));
        draw_badge();
        let name = shared(|p| if p.name.is_empty() { "?".to_string() } else { p.name.clone() });
        let small = TextStyle { align: Align::Center, ..title_style(colors::WHITE) };
        text::draw("HOLA,", vec2(160.0, 50.0), &small);
        let big = TextStyle { size: 2, align: Align::Center, ..title_style(colors::GOLD) };
        text::draw(&name, vec2(160.0, 66.0), &big);
        draw(&Sprite2D { origin: Some(vec2(0.5, 0.5)), ..badge_sprite(vec2(160.0, 120.0)) });
        if (ui::button(Rect::new(120.0, 156.0, 80.0, 14.0), "Back", true) || ui::pressed(Nav::Back)) && !scenes::in_transition() {
            scenes::pop(chosen());
        }
    }
}

struct Form;

impl Scene for Form {
    fn draw(&mut self, _s: &mut SceneContext) {
        screen::clear(Color::hex(0x0B0E14));
        draw_badge();
        text::draw("BITMOTOR EXTRAS", vec2(8.0, 8.0), &title_style(colors::GOLD));
        text::draw("Font::Load, RenderTexture, Dropdown, TextField", vec2(8.0, 20.0), &TextStyle { color: colors::GRAY, ..Default::default() });

        let (x, w, h) = (8.0, 200.0, 14.0);
        ui::panel(Rect::new(4.0, 36.0, 208.0, 100.0), "Profile");
        let mut p = shared(|p| (p.name.clone(), p.look, p.towards));
        ui::text_field(Rect::new(x, 46.0, w, h), "Name", &mut p.0, &TextFieldOptions { placeholder: "your name", max_length: 12, ..Default::default() });
        ui::tooltip("Click or press Enter to type; Enter or Esc to finish");
        ui::dropdown(Rect::new(x, 64.0, w, h), "Transition", &mut p.1, &["Fade", "Wipe", "Slide"], true);
        ui::dropdown(Rect::new(x, 82.0, w, h), "Towards", &mut p.2, &["Left", "Right", "Up", "Down"], p.1 != 0);
        shared(|s| (s.name, s.look, s.towards) = p);
        if ui::button(Rect::new(x, 104.0, 96.0, h), "Go", true) && !scenes::in_transition() {
            scenes::push(Greeting, chosen());
        }
        if ui::button(Rect::new(x + 104.0, 104.0, 96.0, h), "Quit", true) {
            bitmotor::quit();
        }

        // The badge at its size, and enlarged and turning: a RenderTexture is a texture like any other.
        draw(&badge_sprite(vec2(226.0, 40.0)));
        draw(&Sprite2D {
            rotation: time::real_total() as f32 * 0.3,
            scale: vec2(1.25, 1.25),
            origin: Some(vec2(0.5, 0.5)),
            ..badge_sprite(vec2(270.0, 132.0))
        });
        text::draw(if ui::typing() { "typing..." } else { "" }, vec2(8.0, 140.0), &TextStyle { color: colors::LIME, ..Default::default() });
        if !ui::typing() && ui::pressed(Nav::Back) && scenes::count() == 1 {
            bitmotor::quit();
        }
    }
}

struct Extras;

impl Game for Extras {
    fn start(&mut self) {
        let title = Font::load("13_Extras/Assets/fonts/PressStart2P.ttf", &TtfOptions { size: 8.0, smooth: false, ..Default::default() });
        shared(|p| {
            p.title = title;
            p.badge = RenderTexture::new(64, 64, Filter::Nearest);
        });
        scenes::push(Form, Transition::NONE);
    }
    fn update(&mut self) {
        if input::key_pressed(Key::F12) {
            screen::screenshot(None);
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let config = Config { title: "BitMotor 13 - Extras".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, Extras));
}
