//! 07_Text: text, translations and shapes.
//! - Every text comes from lang/en.json or lang/es.json through tr; L switches the language.
//! - A wrapped paragraph (Tab changes its alignment; + and - change the text_scale setting), rich text with
//!   colours, waves and shaking letters, and numbers written the way the language does.
//! - A dialogue box with a Typewriter: Space shows the whole line, or the next one.
//! - Shapes from ui: a spinning star (polygon), circles, a triangle and lines.
//! F11: fullscreen, F12: screenshot, Esc: quit.
use bitmotor::input::{self, Key};
use bitmotor::math::TAU;
use bitmotor::prelude::*;
use bitmotor::tasks::{shared, Shared};
use bitmotor::text::LanguageChanged;
use bitmotor::time::Timer;
use bitmotor::Typewriter;

const HUD: Layer = Layer::Hud;

struct TextExample {
    dialogue: Typewriter,
    line: i32,
    align: Align,
    score: f64,
    time: f32,
    auto_play: bool,
    next_line: Timer,
    language_changed: Shared<bool>,
    on_language: Option<Subscription>,
}

impl TextExample {
    fn say(&mut self) {
        self.dialogue.start(&tr(&format!("text.dialogue.{}", self.line)));
    }
}

impl Game for TextExample {
    fn start(&mut self) {
        self.auto_play = bitmotor::args::has("--frames");
        // Translated texts are read again when the language changes.
        let changed = self.language_changed.clone();
        self.on_language = Some(events::on(move |_: &LanguageChanged| changed.set(true)));
        self.say();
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
            text::set_language(if text::language() == "es" { "en" } else { "es" });
        }
        if self.language_changed.replace(false) {
            self.say();
        }
        if input::key_pressed(Key::Tab) {
            self.align = match self.align {
                Align::Left => Align::Center,
                Align::Center => Align::Right,
                _ => Align::Left,
            };
        }
        if input::key_pressed(Key::Equals) || input::key_pressed(Key::KeypadPlus) {
            settings::edit(|s| s.text_scale += 1.0);
        }
        if input::key_pressed(Key::Minus) || input::key_pressed(Key::KeypadMinus) {
            settings::edit(|s| s.text_scale -= 1.0);
        }
        settings::edit(|s| s.text_scale = math::clamp(s.text_scale, 1.0, 2.0));

        let next = input::key_pressed(Key::Space) || (self.auto_play && self.dialogue.done() && self.next_line.update());
        if next {
            if !self.dialogue.done() {
                self.dialogue.skip();
            } else {
                self.line = (self.line + 1) % 3;
                self.say();
                self.next_line.start();
            }
        }
        self.dialogue.update(time::delta()); // returns how many letters appeared: a "blip" sound would go here

        self.score += time::delta() as f64 * 1234.5;
        self.time += time::delta();
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x141826));
        text::draw(
            &tr("text.title"),
            vec2(160.0, 6.0),
            &TextStyle { size: 2, color: colors::GOLD, align: Align::Center, shadow: colors::BLACK, outline: colors::MAROON, ..Default::default() },
        );

        // A paragraph inside a frame.
        let frame = Rect::new(8.0, 28.0, 150.0, 76.0);
        ui::rect(frame, Color::hex(0x0B0E18), HUD, 0.0);
        ui::rect_outline(frame, colors::SLATE, 1.0, HUD, 0.0);
        text::paragraph(&tr("text.paragraph"), vec2(frame.x + 4.0, frame.y + 4.0), frame.width - 8.0, &TextStyle { align: self.align, ..Default::default() });

        // Rich text and numbers on the right.
        let x = 166.0;
        let y = 28.0 + text::rich(&tr("text.rich"), vec2(x, 28.0), &TextStyle::default(), 146.0) + 6.0;
        let number = TextStyle { color: colors::LIGHT_GRAY, ..Default::default() };
        text::draw(&text::tr_with("text.score", &[&text::number(self.score, 0)]), vec2(x, y), &number);
        text::draw(&text::tr_with("text.short", &[&text::short_number(self.score * 100.0)]), vec2(x, y + 10.0), &number);
        text::draw(&text::tr_with("text.percent", &[&text::percent((self.time as f64 / 8.0) % 1.0, 0)]), vec2(x, y + 20.0), &number);
        text::draw(&text::tr_with("text.clock", &[&text::clock(self.time as f64, true)]), vec2(x, y + 30.0), &number);
        text::paragraph(&tr("text.hint"), vec2(x, y + 44.0), 146.0, &TextStyle { color: colors::GRAY, ..Default::default() });

        // Shapes.
        let star = vec2(30.0, 122.0);
        let points: Vec<Vec2> =
            (0..10).map(|i| star + Vec2::from_angle(self.time + i as f32 * TAU / 10.0, if i % 2 == 1 { 6.0 } else { 14.0 })).collect();
        ui::polygon(&points, colors::GOLD, HUD, 0.0);
        ui::circle_outline(vec2(68.0, 122.0), 13.0, colors::CYAN, 1.0, HUD, 0.0);
        ui::circle(vec2(68.0, 122.0), 6.0 + 2.0 * (self.time * 3.0).sin(), colors::TEAL, HUD, 0.0);
        ui::triangle(vec2(90.0, 135.0), vec2(104.0, 108.0), vec2(118.0, 135.0), colors::CORAL, HUD, 0.0);
        for i in 0..3 {
            let from = vec2(140.0, 122.0);
            ui::line(from, from + Vec2::from_angle(self.time * (1.0 + i as f32), 14.0), colors::LIME, (i + 1) as f32, HUD, 0.0);
        }

        // The dialogue box.
        let talk = Rect::new(8.0, 140.0, 304.0, 34.0);
        ui::rect(talk, Color::hex_alpha(0x05070A, 0.92), HUD, 0.0);
        ui::rect_outline(talk, colors::GOLD, 1.0, HUD, 0.0);
        text::draw_typewriter(&self.dialogue, vec2(talk.x + 6.0, talk.y + 6.0), &TextStyle::default(), talk.width - 12.0);
        if self.dialogue.done() && self.time % 0.8 < 0.5 {
            ui::triangle(
                vec2(talk.right() - 10.0, talk.bottom() - 7.0),
                vec2(talk.right() - 4.0, talk.bottom() - 7.0),
                vec2(talk.right() - 7.0, talk.bottom() - 4.0),
                colors::GOLD,
                HUD,
                0.0,
            );
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = TextExample {
        dialogue: Typewriter::default(),
        line: 0,
        align: Align::Left,
        score: 0.0,
        time: 0.0,
        auto_play: false,
        next_line: Timer::new(2.5),
        language_changed: shared(false),
        on_language: None,
    };
    let config = Config { title: "BitMotor 07 - Text".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
