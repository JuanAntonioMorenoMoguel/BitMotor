//! 02_Input: actions, remapping and replays. There is no drawing here, so the screen colour and the window
//! title show what happens:
//! - Move with WASD, the arrows, the d-pad or the left stick: the colour follows the position.
//! - Jump (Space / South button) flashes the screen white.
//! - R: rebind Jump (press any key, mouse button or pad control; Esc cancels).
//! - F5: start / stop recording. F6: replay the recording (the devices are ignored while it plays).
//! - F11: fullscreen. Esc: quit. The controls are saved on exit and loaded on start (controls.json).
use bitmotor::input::{self, Button, GamepadConnected, InputRecording, Key};
use bitmotor::prelude::*;

#[derive(Clone, Copy)]
enum Action {
    Left,
    Right,
    Up,
    Down,
    Jump,
}
bitmotor::actions!(Action);

struct InputExample {
    position: Vec2, // 0..1 in both axes
    flash: f32,
    recording: InputRecording,
    on_pad: Option<Subscription>,
}

impl Game for InputExample {
    fn start(&mut self) {
        input::bind(Action::Left, "left", &[Key::A.into(), Key::Left.into(), Button::DpadLeft.into(), Button::LeftStickLeft.into()]);
        input::bind(Action::Right, "right", &[Key::D.into(), Key::Right.into(), Button::DpadRight.into(), Button::LeftStickRight.into()]);
        input::bind(Action::Up, "up", &[Key::W.into(), Key::Up.into(), Button::DpadUp.into(), Button::LeftStickUp.into()]);
        input::bind(Action::Down, "down", &[Key::S.into(), Key::Down.into(), Button::DpadDown.into(), Button::LeftStickDown.into()]);
        input::bind(Action::Jump, "jump", &[Key::Space.into(), Button::South.into()]);
        if input::load_bindings("controls.json") {
            bitmotor::info!("Loaded your controls from {}", files::save_path("controls.json").display());
        }
        self.on_pad = Some(events::on(|e: &GamepadConnected| bitmotor::info!("Hello, {}", e.name)));
    }

    fn update(&mut self) {
        if input::key_pressed(Key::Escape) && !input::is_rebinding() {
            bitmotor::quit();
        }
        if input::key_pressed(Key::F11) {
            window::toggle_fullscreen();
        }
        if input::key_pressed(Key::R) && !input::is_rebinding() {
            input::rebind(Action::Jump);
            bitmotor::info!("Press the new control for Jump (Esc cancels)");
        }
        if input::key_pressed(Key::F5) {
            if input::is_recording() {
                self.recording = input::stop_recording();
                bitmotor::info!("Recorded {} updates, {} changes", self.recording.ticks, self.recording.changes.len());
            } else {
                input::start_recording();
                bitmotor::info!("Recording...");
            }
        }
        if input::key_pressed(Key::F6) && !self.recording.changes.is_empty() {
            self.position = vec2(0.5, 0.5);
            input::replay(&self.recording);
            bitmotor::info!("Replaying");
        }

        // Analog with a stick, 0 or 1 with keys; length at most 1 on diagonals.
        let movement = input::axis2(Action::Left, Action::Right, Action::Up, Action::Down);
        self.position.x = math::clamp(self.position.x + movement.x * 0.6 * time::delta(), 0.0, 1.0);
        self.position.y = math::clamp(self.position.y + movement.y * 0.6 * time::delta(), 0.0, 1.0);

        if input::pressed(Action::Jump) {
            self.flash = 1.0;
            input::rumble(0.3, 0.6, 0.15);
        }
        self.flash = math::approach(self.flash, 0.0, 4.0 * time::delta());
    }

    fn draw(&mut self) {
        let place = colors::NAVY.lerp(colors::CRIMSON, self.position.x).lerp(colors::GOLD, self.position.y * 0.6);
        screen::clear(place.lerp(colors::WHITE, self.flash));

        let state = if input::is_rebinding() {
            "press a control for Jump"
        } else if input::is_replaying() {
            "replaying"
        } else if input::is_recording() {
            "recording"
        } else {
            "R rebind, F5 record, F6 replay"
        };
        window::set_title(&format!(
            "BitMotor 02 - Input | Jump: {} / {} | {} | {}",
            input::key_name(Action::Jump),
            input::button_name(Action::Jump),
            if input::using_gamepad() { "gamepad" } else { "keyboard" },
            state
        ));
    }

    fn stop(&mut self) {
        input::save_bindings("controls.json");
    }
}

fn main() {
    let game = InputExample { position: vec2(0.5, 0.5), flash: 0.0, recording: InputRecording::default(), on_pad: None };
    let config = Config { title: "BitMotor 02 - Input".into(), width: 320, height: 180, window_width: 960, window_height: 540, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
