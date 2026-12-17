//! 08_UI: an options menu made with the immediate UI, on the player's settings.
//! - Mouse, keyboard (arrows or WASD, Enter, Esc) or gamepad (D-pad or stick, A, B).
//! - Volumes, fullscreen, text size and language change at once; "Save" writes settings.json, so the game
//!   starts with them next time. "Reset" asks first, in a modal window.
//! - Hover a widget (or move the focus onto it) to see its tooltip.
//! - Below the menu: a health bar, an LED meter and the prompt of an action for the device in use.
//! F12: screenshot. Esc closes the window that is open, or quits.
use bitmotor::input::{self, Button, Key};
use bitmotor::prelude::*;
use bitmotor::time::Timer;
use bitmotor::ui::Nav;

#[derive(Clone, Copy)]
enum Action {
    Accept,
}
bitmotor::actions!(Action);

struct UiExample {
    click: Sound,
    confirm_reset: bool,
    saved: Timer,
    health: f32,
}

fn next_language() {
    let codes = text::languages();
    if codes.is_empty() {
        return;
    }
    let current = text::language();
    let next = match codes.iter().position(|c| *c == current) {
        Some(i) if i + 1 < codes.len() => codes[i + 1].clone(),
        _ => codes[0].clone(),
    };
    text::set_language(&next);
}

impl Game for UiExample {
    fn start(&mut self) {
        input::bind(Action::Accept, "accept", &[Key::Enter.into(), Button::South.into()]);
        self.saved.elapsed = self.saved.duration; // not shown until the first save
        // A short tick for every press of a button or toggle.
        self.click = Sound::synth(0.03, 5, |v, u, dt| synth::sine(v.advance(0, 1200.0, dt)) * synth::fall(u, 1.0) * 0.15);
        let click = self.click.clone();
        ui::on_click(move || click.play(1.0, 1.0, 0.0));
    }

    fn update(&mut self) {
        if input::key_pressed(Key::F12) {
            screen::screenshot(None);
        }
        self.health = 0.5 + 0.5 * (time::total() as f32 * 0.8).sin();
        self.saved.update();
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x0B0E14));
        // The widgets edit a copy; it goes back into the settings when something changed.
        let mut s = settings::get();

        let panel = Rect::new(40.0, 14.0, 240.0, 124.0);
        ui::panel(panel, &tr("ui.title"));
        let (x, w, h, gap) = (48.0, 224.0, 13.0, 15.0);
        let mut y = 24.0;
        let mut row = || {
            let r = Rect::new(x, y, w, h);
            y += gap;
            r
        };

        let mut changed = false;
        changed |= ui::slider(row(), &tr("ui.master"), &mut s.master_volume, 0.0, 1.0, 0.05, true);
        ui::tooltip(&tr("ui.volume.tip"));
        changed |= ui::slider(row(), &tr("ui.music"), &mut s.music_volume, 0.0, 1.0, 0.05, true);
        ui::tooltip(&tr("ui.volume.tip"));
        changed |= ui::slider(row(), &tr("ui.sound"), &mut s.sound_volume, 0.0, 1.0, 0.05, true);
        ui::tooltip(&tr("ui.volume.tip"));
        changed |= ui::toggle(row(), &tr("ui.fullscreen"), &mut s.fullscreen, true);
        let scale_label = text::tr_with("ui.textscale", &[&text::number(s.text_scale as f64, 0)]);
        changed |= ui::slider(row(), &scale_label, &mut s.text_scale, 1.0, 2.0, 1.0, true);
        let language = text::tr_with("ui.language", &[&text::language_name(&text::language())]);
        if ui::button(row(), &language, true) {
            next_language();
        }
        ui::tooltip(&tr("ui.language.tip"));
        if changed {
            settings::edit(|settings| *settings = s.clone());
            settings::apply();
        }

        // Save / Reset / Quit side by side: Left and Right move between them.
        let third = ((w - 4.0) / 3.0).floor();
        if ui::button(Rect::new(x, y, third, h), &tr("ui.save"), true) {
            settings::save();
            self.saved.start();
        }
        if ui::button(Rect::new(x + third + 2.0, y, third, h), &tr("ui.reset"), true) {
            self.confirm_reset = true;
        }
        if ui::button(Rect::new(x + 2.0 * (third + 2.0), y, third, h), &tr("ui.quit"), true) {
            bitmotor::quit();
        }
        if !self.saved.done() {
            text::draw(&tr("ui.saved"), vec2(160.0, panel.bottom() + 4.0), &TextStyle { color: colors::LIME, align: Align::Center, ..Default::default() });
        }

        // Widgets that only show something.
        text::draw(&tr("ui.health"), vec2(8.0, 152.0), &TextStyle::default());
        ui::bar(Rect::new(48.0, 152.0, 80.0, 7.0), self.health, colors::RED);
        ui::segments(Rect::new(48.0, 163.0, 80.0, 7.0), self.health, colors::LIME, 3.0);
        ui::prompt(vec2(200.0, 156.0), Action::Accept, &tr("ui.accept"));

        if self.confirm_reset {
            let window = Rect::new(80.0, 56.0, 160.0, 54.0);
            ui::begin_modal(window, &tr("ui.reset.title"));
            text::paragraph(&tr("ui.reset.ask"), vec2(window.x + 8.0, window.y + 10.0), window.width - 16.0, &TextStyle::default());
            if ui::button(Rect::new(window.x + 8.0, window.y + 34.0, 68.0, h), &tr("ui.yes"), true) {
                settings::reset();
                self.confirm_reset = false;
            }
            if ui::button(Rect::new(window.right() - 76.0, window.y + 34.0, 68.0, h), &tr("ui.no"), true) || ui::pressed(Nav::Back) {
                self.confirm_reset = false;
            }
            ui::end_modal();
        } else if ui::pressed(Nav::Back) {
            bitmotor::quit();
        }
    }
}

fn main() {
    bitmotor::set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let game = UiExample { click: Sound::default(), confirm_reset: false, saved: Timer::new(2.0), health: 1.0 };
    let config = Config { title: "BitMotor 08 - UI".into(), width: 320, height: 180, window_width: 1280, window_height: 720, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
