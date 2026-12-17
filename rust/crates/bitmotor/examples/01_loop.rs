//! 01_Loop: the game loop and the core modules that do not need drawing yet.
//! - update runs 60 times per second with a fixed delta; draw runs once per frame.
//! - The background colour breathes with time, and every 3 seconds a hit stop freezes it for a moment.
//! - The title shows the frames and updates per second.
//! - A small save (serde) counts how many times the example has been opened.
//! - Window events (resize, focus) arrive as events.
//! Run it with `--frames 120` to make it quit by itself; `--tickrate 30` changes the updates per second.
use bitmotor::input::{key_pressed, Key};
use bitmotor::prelude::*;
use bitmotor::time::Timer;
use bitmotor::window::{FocusChanged, WindowResized};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Stats {
    launches: i32,
    seconds_played: f64,
}

struct LoopExample {
    stats: Stats,
    title_timer: Timer,
    hit_timer: Timer,
    last_frame: u64,
    last_tick: u64,
    pulse: f32,
    subscriptions: Vec<Subscription>,
}

impl Game for LoopExample {
    fn start(&mut self) {
        self.stats = data::load::<Stats>("stats.json").unwrap_or_default();
        self.stats.launches += 1;
        bitmotor::info!(
            "Opened {} times, {:.1} s played. Save: {}",
            self.stats.launches,
            self.stats.seconds_played,
            files::save_path("stats.json").display()
        );
        self.subscriptions.push(events::on(|e: &WindowResized| bitmotor::info!("Window resized to {}x{} pixels", e.width, e.height)));
        self.subscriptions.push(events::on(|e: &FocusChanged| {
            bitmotor::info!("{}", if e.focused { "Focus back: carry on" } else { "Focus lost: a real game would pause here" })
        }));
    }

    fn update(&mut self) {
        if key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        // Fixed step: time::delta() is always 1 / tick rate here.
        self.pulse += time::delta();
        if self.hit_timer.update() {
            time::hit_stop(0.25);
            self.hit_timer.start();
            bitmotor::info!("Hit stop at {:.2} s of game time", time::total());
        }
    }

    fn draw(&mut self) {
        // Draw sees real frames: interpolate with alpha so the motion is smooth between updates.
        let t = self.pulse + time::alpha() / 60.0;
        let breath = 0.5 + 0.5 * (t * 2.0).sin();
        let background = if time::in_hit_stop() { colors::WHITE } else { colors::NAVY.lerp(colors::TEAL, breath) };
        screen::clear(background);

        if self.title_timer.update_by(time::real_delta()) {
            let fps = (time::frame() - self.last_frame) as f32 / self.title_timer.duration;
            let ups = (time::tick() - self.last_tick) as f32 / self.title_timer.duration;
            window::set_title(&format!("BitMotor 01 - Loop | {fps:.0} FPS | {ups:.0} updates/s"));
            self.last_frame = time::frame();
            self.last_tick = time::tick();
            self.title_timer.start();
        }
    }

    fn stop(&mut self) {
        self.stats.seconds_played += time::real_total();
        if data::save("stats.json", &self.stats) {
            bitmotor::info!("Saved: {}", data::to_json(&self.stats));
        }
    }
}

fn main() {
    let game = LoopExample {
        stats: Stats::default(),
        title_timer: Timer::new(0.5),
        hit_timer: Timer::new(3.0),
        last_frame: 0,
        last_tick: 0,
        pulse: 0.0,
        subscriptions: Vec::new(),
    };
    let config = Config {
        title: "BitMotor 01 - Loop".into(),
        version: "1.0".into(),
        width: 320,
        height: 180,
        window_width: 960,
        window_height: 540,
        tick_rate: bitmotor::args::get_i32("--tickrate", 60),
        ..Default::default()
    };
    std::process::exit(bitmotor::run(config, game));
}
