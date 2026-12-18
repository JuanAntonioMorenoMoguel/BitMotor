//! 00_Window: the smallest BitMotor program. Opens a window and waits until you close it (Esc or the X).
//! F12 saves a screenshot in the save folder. Run it with `--frames 60` to make it quit by itself after 60
//! frames, and add `--screenshot window.png` to keep that last frame.
use bitmotor::input::{key_pressed, Key};
use bitmotor::prelude::*;

struct HelloWindow;

impl Game for HelloWindow {
    fn start(&mut self) {
        bitmotor::info!("BitMotor {}: window open, press Esc to close it", env!("CARGO_PKG_VERSION"));
    }
    fn update(&mut self) {
        if key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        if key_pressed(Key::F12) {
            screen::screenshot(None); // Screenshots/<date>_<time>.png
        }
    }
    fn stop(&mut self) {
        bitmotor::info!("Bye");
    }
}

fn main() {
    let config = Config { title: "BitMotor 00 - Window".into(), window_width: 960, window_height: 540, ..Default::default() };
    std::process::exit(bitmotor::run(config, HelloWindow));
}
