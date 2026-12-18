//! 03_Scenes: scenes, managers, tasks and a service. The screen colour and the window title show what
//! happens:
//! - Title (navy): Enter / South button starts a game with a fade; it also starts by itself after 3 s.
//! - Play: a "3, 2, 1" countdown (a task), then the colour breathes (a manager) while a clock (another
//!   manager) runs for 10 s. P / Start pauses.
//! - Pause: the game stays visible behind and frozen (draw_below). P resumes, Q goes back to the title.
//! - Game over (red): shows the score; back to the title after 3 s or with Enter.
//! - A Stats service counts the games played across launches (stats.json).
//! - Settings (settings.json): F11 toggles fullscreen and T shows the timer during a game; both are saved,
//!   so the next launch opens the same way. The game adds show_timer to the standard settings.
//! Esc on the title: quit.
use bitmotor::input::{self, Button, Key};
use bitmotor::prelude::*;
use bitmotor::scenes::{Manager, Managers, Scene, SceneContext, Transition};
use bitmotor::services::Service;
use bitmotor::tasks::{shared, Sequence, Shared};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy)]
enum Action {
    Confirm,
    Pause,
    Quit,
}
bitmotor::actions!(Action);

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct SavedStats {
    games: i32,
}

/// Lives for the whole game, across scenes.
#[derive(Default)]
struct Stats {
    saved: SavedStats,
}

impl Service for Stats {
    fn start(&mut self) {
        self.saved = data::load("stats.json").unwrap_or_default();
    }
    fn stop(&mut self) {
        data::save("stats.json", &self.saved);
    }
}

/// The standard settings plus this game's own.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ExampleSettings {
    #[serde(flatten)]
    base: Settings,
    show_timer: bool,
}

impl Default for ExampleSettings {
    fn default() -> Self {
        Self { base: Settings::default(), show_timer: true }
    }
}
bitmotor::game_settings!(ExampleSettings, base);

fn show_timer() -> bool {
    settings::with(|s: &mut ExampleSettings| s.show_timer)
}

/// The background colour of a game: breathes between two colours. Frozen until `running`.
struct Pulse {
    seconds: f32,
    running: Shared<bool>,
}

impl Manager for Pulse {
    fn update(&mut self, _: &Managers) {
        if self.running.get() {
            self.seconds += time::delta();
        }
    }
    fn draw(&mut self, _: &Managers) {
        if self.running.get() {
            let breath = 0.5 + 0.5 * (self.seconds * 3.0).sin();
            screen::clear(colors::DARK_GREEN.lerp(colors::TEAL, breath));
        }
    }
}

/// Counts down the time of a game and ends it.
struct Clock {
    left: f32,
    score: i32,
    running: Shared<bool>,
}

impl Manager for Clock {
    fn update(&mut self, _: &Managers) {
        if !self.running.get() {
            return;
        }
        self.left -= time::delta();
        self.score = ((10.0 - self.left) * 10.0) as i32;
        if self.left <= 0.0 && !scenes::in_transition() {
            scenes::replace(GameOver { score: self.score }, Transition::fade(0.8, colors::DARK_RED));
        }
    }
}

struct Play {
    countdown: Shared<i32>,
    running: Shared<bool>,
}

impl Scene for Play {
    fn init(&mut self, s: &mut SceneContext) {
        s.add(Pulse { seconds: 0.0, running: self.running.clone() });
        s.add(Clock { left: 10.0, score: 0, running: self.running.clone() });
    }

    fn enter(&mut self, s: &mut SceneContext) {
        services::with(|stats: &mut Stats| stats.saved.games += 1);
        let (countdown, running) = (self.countdown.clone(), self.running.clone());
        s.run(Sequence::new().wait(1.0).run(move || countdown.set(countdown.get() - 1)).repeat(3).run(move || running.set(true)));
    }

    fn update(&mut self, _: &mut SceneContext) {
        if input::pressed(Action::Pause) {
            scenes::push(Pause, Transition::NONE);
        }
    }

    fn draw(&mut self, s: &mut SceneContext) {
        let countdown = self.countdown.get();
        if countdown > 0 {
            screen::clear(colors::SLATE);
            window::set_title(&format!("03_Scenes - {countdown}..."));
        } else if show_timer() {
            window::set_title(&format!("03_Scenes - {:.1} s left (T hides the timer)", s.get::<Clock>().left));
        } else {
            window::set_title("03_Scenes - playing (T shows the timer)");
        }
    }
}

struct Pause;

impl Scene for Pause {
    fn init(&mut self, s: &mut SceneContext) {
        s.draw_below = true;
    }
    fn update(&mut self, _: &mut SceneContext) {
        if input::pressed(Action::Pause) {
            scenes::pop(Transition::NONE);
        }
        if input::pressed(Action::Quit) || input::key_pressed(Key::Q) {
            scenes::clear(Transition::fade(0.6, colors::BLACK));
            scenes::push(Title, Transition::NONE); // goes in at the middle of the fade
        }
    }
    fn draw(&mut self, _: &mut SceneContext) {
        window::set_title("03_Scenes - PAUSED (P resume, Q title)");
    }
}

struct GameOver {
    score: i32,
}

fn back_to_title() {
    if !scenes::in_transition() {
        scenes::replace(Title, Transition::fade(0.6, colors::BLACK));
    }
}

impl Scene for GameOver {
    fn enter(&mut self, s: &mut SceneContext) {
        s.run(Sequence::new().wait(3.0).run(back_to_title));
    }
    fn update(&mut self, _: &mut SceneContext) {
        if input::pressed(Action::Confirm) {
            back_to_title();
        }
    }
    fn draw(&mut self, _: &mut SceneContext) {
        screen::clear(colors::DARK_RED);
        window::set_title(&format!("03_Scenes - game over, score {}", self.score));
    }
}

struct Title;

fn start_game() {
    if !scenes::in_transition() {
        scenes::replace(Play { countdown: shared(3), running: shared(false) }, Transition::fade(0.6, colors::BLACK));
    }
}

impl Scene for Title {
    fn enter(&mut self, s: &mut SceneContext) {
        s.run(Sequence::new().wait(3.0).run(start_game));
    }
    fn update(&mut self, _: &mut SceneContext) {
        if input::pressed(Action::Confirm) {
            start_game();
        }
        if input::pressed(Action::Quit) {
            bitmotor::quit();
        }
    }
    fn draw(&mut self, _: &mut SceneContext) {
        screen::clear(colors::NAVY);
        let games = services::with(|stats: &mut Stats| stats.saved.games);
        window::set_title(&format!("03_Scenes - press Enter ({games} games played)"));
    }
}

struct ScenesExample;

impl Game for ScenesExample {
    fn start(&mut self) {
        input::bind(Action::Confirm, "confirm", &[Key::Enter.into(), Key::Space.into(), Button::South.into()]);
        input::bind(Action::Pause, "pause", &[Key::P.into(), Button::Start.into()]);
        input::bind(Action::Quit, "quit", &[Key::Escape.into(), Button::Back.into()]);
        settings::adopt::<ExampleSettings>();
        services::add(Stats::default());
        scenes::push(Title, Transition::NONE);
    }

    /// Global, whatever the scene.
    fn update(&mut self) {
        if input::key_pressed(Key::F11) {
            window::toggle_fullscreen(); // also updates the fullscreen setting
            settings::save();
        }
        if input::key_pressed(Key::T) {
            settings::with(|s: &mut ExampleSettings| s.show_timer = !s.show_timer);
            settings::save();
        }
    }
}

fn main() {
    let config = Config { title: "03_Scenes".into(), width: 320, height: 180, ..Default::default() };
    std::process::exit(bitmotor::run(config, ScenesExample));
}
