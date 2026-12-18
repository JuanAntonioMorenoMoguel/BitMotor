//! Keyboard, mouse (winit) and gamepads (gilrs) into Input.

use super::input::{self, detail, Button, Key, MouseButton, PadAxis};
use crate::math::Vec2;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

macro_rules! keys {
    ($code:expr, $($winit:ident => $ours:ident),+ $(,)?) => {
        match $code { $(KeyCode::$winit => Some(Key::$ours),)+ _ => None }
    };
}

fn key_of(code: KeyCode) -> Option<Key> {
    keys!(code,
        KeyA => A, KeyB => B, KeyC => C, KeyD => D, KeyE => E, KeyF => F, KeyG => G, KeyH => H, KeyI => I,
        KeyJ => J, KeyK => K, KeyL => L, KeyM => M, KeyN => N, KeyO => O, KeyP => P, KeyQ => Q, KeyR => R,
        KeyS => S, KeyT => T, KeyU => U, KeyV => V, KeyW => W, KeyX => X, KeyY => Y, KeyZ => Z,
        Digit0 => Num0, Digit1 => Num1, Digit2 => Num2, Digit3 => Num3, Digit4 => Num4, Digit5 => Num5,
        Digit6 => Num6, Digit7 => Num7, Digit8 => Num8, Digit9 => Num9,
        F1 => F1, F2 => F2, F3 => F3, F4 => F4, F5 => F5, F6 => F6, F7 => F7, F8 => F8, F9 => F9, F10 => F10,
        F11 => F11, F12 => F12,
        Space => Space, Enter => Enter, Escape => Escape, Backspace => Backspace, Tab => Tab,
        ArrowLeft => Left, ArrowRight => Right, ArrowUp => Up, ArrowDown => Down,
        ShiftLeft => LeftShift, ShiftRight => RightShift, ControlLeft => LeftCtrl, ControlRight => RightCtrl,
        AltLeft => LeftAlt, AltRight => RightAlt, Insert => Insert, Delete => Delete, Home => Home, End => End,
        PageUp => PageUp, PageDown => PageDown, Minus => Minus, Equal => Equals, BracketLeft => LeftBracket,
        BracketRight => RightBracket, Backslash => Backslash, Semicolon => Semicolon, Quote => Apostrophe,
        Backquote => Grave, Comma => Comma, Period => Period, Slash => Slash, CapsLock => CapsLock,
        Numpad0 => Keypad0, Numpad1 => Keypad1, Numpad2 => Keypad2, Numpad3 => Keypad3, Numpad4 => Keypad4,
        Numpad5 => Keypad5, Numpad6 => Keypad6, Numpad7 => Keypad7, Numpad8 => Keypad8, Numpad9 => Keypad9,
        NumpadEnter => KeypadEnter, NumpadAdd => KeypadPlus, NumpadSubtract => KeypadMinus,
        NumpadMultiply => KeypadMultiply, NumpadDivide => KeypadDivide, NumpadDecimal => KeypadPeriod,
    )
}

/// A window event that is input. Returns true if it was.
pub(crate) fn window_event(event: &WindowEvent) -> bool {
    match event {
        WindowEvent::KeyboardInput { event, .. } => {
            if let PhysicalKey::Code(code) = event.physical_key {
                if let Some(key) = key_of(code) {
                    let down = event.state == ElementState::Pressed;
                    if event.repeat {
                        detail::key_repeat(key);
                    } else {
                        detail::key(key, down);
                    }
                }
            }
            if event.state == ElementState::Pressed {
                if let Some(text) = &event.text {
                    if text.chars().all(|c| !c.is_control()) {
                        detail::text(text);
                    }
                }
            }
            true
        }
        WindowEvent::CursorMoved { position, .. } => {
            let logical = crate::screen::to_logical(Vec2::new(position.x as f32, position.y as f32));
            detail::mouse_move(logical);
            true
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                winit::event::MouseButton::Left => Some(MouseButton::Left),
                winit::event::MouseButton::Right => Some(MouseButton::Right),
                winit::event::MouseButton::Middle => Some(MouseButton::Middle),
                winit::event::MouseButton::Back => Some(MouseButton::X1),
                winit::event::MouseButton::Forward => Some(MouseButton::X2),
                _ => None,
            };
            if let Some(b) = button {
                detail::mouse_button(b, *state == ElementState::Pressed);
            }
            true
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let amount = match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            };
            detail::mouse_wheel(amount);
            true
        }
        _ => false,
    }
}

/// Gamepads, polled once per frame.
pub(crate) struct Pads {
    gilrs: Option<gilrs::Gilrs>,
    active: Option<gilrs::GamepadId>,
}

impl Pads {
    pub fn start() -> Pads {
        let gilrs = match gilrs::Gilrs::new() {
            Ok(g) => Some(g),
            Err(gilrs::Error::NotImplemented(g)) => Some(g),
            Err(e) => {
                crate::warn!("Gamepads are not available: {e}");
                None
            }
        };
        let mut pads = Pads { gilrs, active: None };
        if let Some(g) = &pads.gilrs {
            let connected: Vec<(gilrs::GamepadId, String)> = g.gamepads().map(|(id, p)| (id, p.name().to_string())).collect();
            for (id, name) in connected {
                pads.connected(id, &name);
            }
        }
        pads
    }

    fn connected(&mut self, id: gilrs::GamepadId, name: &str) {
        crate::info!("Gamepad connected: {name}");
        self.active = Some(id);
        detail::pad_connected(true);
        crate::events::emit(&input::GamepadConnected { name: name.to_string() });
    }

    pub fn poll(&mut self) {
        let Some(gilrs) = &mut self.gilrs else { return };
        let mut events = Vec::new();
        while let Some(event) = gilrs.next_event() {
            events.push(event);
        }
        for gilrs::Event { id, event, .. } in events {
            use gilrs::EventType as E;
            match event {
                E::Connected => {
                    let name = self.gilrs.as_ref().map(|g| g.gamepad(id).name().to_string()).unwrap_or_default();
                    self.connected(id, &name);
                }
                E::Disconnected => {
                    let name = self.gilrs.as_ref().map(|g| g.gamepad(id).name().to_string()).unwrap_or_default();
                    crate::info!("Gamepad disconnected: {name}");
                    if self.active == Some(id) {
                        self.active = None;
                    }
                    let any = self.gilrs.as_ref().is_some_and(|g| g.gamepads().any(|(other, p)| other != id && p.is_connected()));
                    detail::pad_connected(any);
                    crate::events::emit(&input::GamepadDisconnected { name });
                }
                E::ButtonPressed(b, _) | E::ButtonReleased(b, _) => {
                    self.active = Some(id);
                    if let Some(button) = button_of(b) {
                        detail::pad_button(button, matches!(event, E::ButtonPressed(..)));
                    }
                }
                E::ButtonChanged(b, value, _) => {
                    self.active = Some(id);
                    match b {
                        gilrs::Button::LeftTrigger2 => detail::pad_axis(PadAxis::LeftTrigger, value),
                        gilrs::Button::RightTrigger2 => detail::pad_axis(PadAxis::RightTrigger, value),
                        _ => {}
                    }
                }
                E::AxisChanged(axis, value, _) => {
                    self.active = Some(id);
                    // gilrs: up is +Y; BitMotor (like SDL): down is +Y.
                    match axis {
                        gilrs::Axis::LeftStickX => detail::pad_axis(PadAxis::LeftX, value),
                        gilrs::Axis::LeftStickY => detail::pad_axis(PadAxis::LeftY, -value),
                        gilrs::Axis::RightStickX => detail::pad_axis(PadAxis::RightX, value),
                        gilrs::Axis::RightStickY => detail::pad_axis(PadAxis::RightY, -value),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if let Some((low, high, seconds)) = detail::take_rumble() {
            self.rumble(low, high, seconds);
        }
    }

    fn rumble(&mut self, low: f32, high: f32, seconds: f32) {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        let (Some(gilrs), Some(id)) = (&mut self.gilrs, self.active) else { return };
        if !gilrs.gamepad(id).is_ff_supported() {
            return;
        }
        let ms = (seconds * 1000.0) as u32;
        let strength = |v: f32| (v.clamp(0.0, 1.0) * u16::MAX as f32) as u16;
        let play = Replay { play_for: Ticks::from_ms(ms), ..Default::default() };
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: strength(low) }, scheduling: play, ..Default::default() })
            .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: strength(high) }, scheduling: play, ..Default::default() })
            .gamepads(&[id])
            .finish(gilrs);
        if let Ok(effect) = effect {
            let _ = effect.play();
        }
    }
}

fn button_of(b: gilrs::Button) -> Option<Button> {
    use gilrs::Button as G;
    Some(match b {
        G::South => Button::South,
        G::East => Button::East,
        G::West => Button::West,
        G::North => Button::North,
        G::Select => Button::Back,
        G::Mode => Button::Guide,
        G::Start => Button::Start,
        G::LeftThumb => Button::LeftStick,
        G::RightThumb => Button::RightStick,
        G::LeftTrigger => Button::LeftShoulder,
        G::RightTrigger => Button::RightShoulder,
        G::DPadUp => Button::DpadUp,
        G::DPadDown => Button::DpadDown,
        G::DPadLeft => Button::DpadLeft,
        G::DPadRight => Button::DpadRight,
        _ => return None,
    })
}
