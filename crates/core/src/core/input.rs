//! Keyboard, mouse and gamepad. The game names its actions and binds them once:
//!     #[derive(Clone, Copy)] enum Action { Left, Right, Up, Down, Jump }
//!     bitmotor::actions!(Action);
//!
//!     fn start(&mut self) {
//!         input::bind(Action::Jump, "jump", &[Key::Space.into(), Key::W.into(), Button::South.into()]);
//!         input::load_bindings("controls.json"); // the player's remapped controls, if any
//!     }
//!     fn update(&mut self) {
//!         if input::pressed(Action::Jump) { jump(); }
//!         velocity.x = input::axis(Action::Left, Action::Right) * speed;   // analog with a stick
//!     }
//!
//! down/pressed/released are per update: with tick rate 60 a press is seen by exactly one update, even if
//! the frame runs several updates or none. Read them in update, not in draw.

pub use super::keys::{Button, Control, Key, MouseButton};
use crate::math::Vec2;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

/// Something that names an action: a C-like enum (with `bitmotor::actions!`) or a number.
pub trait ActionId: Copy {
    fn index(self) -> usize;
}
impl ActionId for usize {
    fn index(self) -> usize {
        self
    }
}
impl ActionId for u32 {
    fn index(self) -> usize {
        self as usize
    }
}
impl ActionId for i32 {
    fn index(self) -> usize {
        if self < 0 { usize::MAX } else { self as usize }
    }
}

/// Makes a C-like enum usable as an action: `bitmotor::actions!(Action);`.
#[macro_export]
macro_rules! actions {
    ($($t:ty),+) => {$(
        impl $crate::input::ActionId for $t {
            fn index(self) -> usize { self as usize }
        }
    )+};
}

/// Sent when a gamepad is plugged in or removed.
#[derive(Clone, Debug)]
pub struct GamepadConnected {
    pub name: String,
}
#[derive(Clone, Debug)]
pub struct GamepadDisconnected {
    pub name: String,
}

/// Action changes recorded with input::start_recording, to replay them (demos, bug reports, tests).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct InputChange {
    /// Update number since the recording started.
    pub tick: u64,
    pub action: i32,
    /// 0 released, 1 fully pressed, in between for sticks and triggers.
    pub strength: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct InputRecording {
    /// Names at recording time, to check the replay matches.
    pub actions: Vec<String>,
    pub changes: Vec<InputChange>,
    /// Length in updates.
    pub ticks: u64,
}

const DOWN_THRESHOLD: f32 = 0.5;
pub const STICK_DEAD_ZONE: f32 = 0.2;

#[derive(Clone, Copy, Default)]
struct Digital {
    down: bool,
    latch_press: bool,
    tick_down: bool,
    previous_tick: bool,
    frame_latch: bool,
    frame_down: bool,
    frame_edge: bool,
}

impl Digital {
    fn set(&mut self, down: bool) {
        if down && !self.down {
            self.latch_press = true;
            self.frame_latch = true;
        }
        self.down = down;
    }
    fn tick(&mut self) {
        self.previous_tick = self.tick_down;
        self.tick_down = self.down || self.latch_press;
        self.latch_press = false;
    }
    fn tick_frame(&mut self) {
        self.frame_down = self.down || self.frame_latch;
        self.frame_edge = self.frame_latch;
        self.frame_latch = false;
    }
    fn pressed(&self) -> bool {
        self.tick_down && !self.previous_tick
    }
    fn released(&self) -> bool {
        !self.tick_down && self.previous_tick
    }
}

#[derive(Clone, Default)]
struct ActionData {
    name: String,
    bound: bool,
    defaults: Vec<Control>,
    controls: Vec<Control>,
    forced: bool,
    strength: f32,
    previous: f32,
}

/// Gamepad axes as the platform layer gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

struct State {
    keys: [Digital; Key::COUNT],
    mouse: [Digital; MouseButton::COUNT],
    pad: [Digital; Button::COUNT],
    axes: [f32; 6],
    mouse_position: Vec2,
    pending_mouse_delta: Vec2,
    tick_mouse_delta: Vec2,
    pending_wheel: f32,
    tick_wheel: f32,
    frame_mouse_start: Vec2,
    frame_mouse_delta: Vec2,
    frame_pending_wheel: f32,
    frame_wheel: f32,
    analog_frame: [bool; Button::COUNT],
    analog_previous_frame: [bool; Button::COUNT],
    using_gamepad: bool,
    has_gamepad: bool,
    mouse_forced: bool,
    actions: Vec<ActionData>,
    pending_text: String,
    frame_text: String,
    pending_keys: Vec<Key>,
    frame_keys: Vec<Key>,
    rebind_action: Option<usize>,
    rebind_ended: bool,
    frame_rebind_ended: bool,
    recording: bool,
    record: InputRecording,
    recorded_strength: Vec<f32>,
    replaying: bool,
    playback: InputRecording,
    playback_next: usize,
    playback_tick: u64,
    playback_strength: Vec<f32>,
    rumble: Option<(f32, f32, f32)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            keys: [Digital::default(); Key::COUNT],
            mouse: [Digital::default(); MouseButton::COUNT],
            pad: [Digital::default(); Button::COUNT],
            axes: [0.0; 6],
            mouse_position: Vec2::ZERO,
            pending_mouse_delta: Vec2::ZERO,
            tick_mouse_delta: Vec2::ZERO,
            pending_wheel: 0.0,
            tick_wheel: 0.0,
            frame_mouse_start: Vec2::ZERO,
            frame_mouse_delta: Vec2::ZERO,
            frame_pending_wheel: 0.0,
            frame_wheel: 0.0,
            analog_frame: [false; Button::COUNT],
            analog_previous_frame: [false; Button::COUNT],
            using_gamepad: false,
            has_gamepad: false,
            mouse_forced: false,
            actions: Vec::new(),
            pending_text: String::new(),
            frame_text: String::new(),
            pending_keys: Vec::new(),
            frame_keys: Vec::new(),
            rebind_action: None,
            rebind_ended: false,
            frame_rebind_ended: false,
            recording: false,
            record: InputRecording::default(),
            recorded_strength: Vec::new(),
            replaying: false,
            playback: InputRecording::default(),
            playback_next: 0,
            playback_tick: 0,
            playback_strength: Vec::new(),
            rumble: None,
        }
    }
}

thread_local! {
    static NOW: RefCell<State> = RefCell::new(State::default());
}

fn read<R>(f: impl FnOnce(&State) -> R) -> R {
    NOW.with(|n| f(&n.borrow()))
}
fn write<R>(f: impl FnOnce(&mut State) -> R) -> R {
    NOW.with(|n| f(&mut n.borrow_mut()))
}

fn find(s: &State, action: usize) -> Option<&ActionData> {
    s.actions.get(action).filter(|a| a.bound)
}

fn dead_zone(stick: Vec2) -> Vec2 {
    let length = stick.length();
    if length <= STICK_DEAD_ZONE {
        return Vec2::ZERO;
    }
    let scaled = ((length - STICK_DEAD_ZONE) / (1.0 - STICK_DEAD_ZONE)).min(1.0);
    stick / length * scaled
}

fn stick(s: &State, right: bool) -> Vec2 {
    let a = &s.axes;
    dead_zone(if right { Vec2::new(a[2], a[3]) } else { Vec2::new(a[0], a[1]) })
}

/// Analog value of triggers and stick directions; -1 for digital buttons.
fn analog(s: &State, button: Button) -> f32 {
    use Button::*;
    match button {
        LeftTrigger => s.axes[4],
        RightTrigger => s.axes[5],
        LeftStickUp => (-stick(s, false).y).max(0.0),
        LeftStickDown => stick(s, false).y.max(0.0),
        LeftStickLeft => (-stick(s, false).x).max(0.0),
        LeftStickRight => stick(s, false).x.max(0.0),
        RightStickUp => (-stick(s, true).y).max(0.0),
        RightStickDown => stick(s, true).y.max(0.0),
        RightStickLeft => (-stick(s, true).x).max(0.0),
        RightStickRight => stick(s, true).x.max(0.0),
        _ => -1.0,
    }
}

fn strength_of(s: &State, control: Control) -> f32 {
    match control {
        Control::Key(k) => f32::from(u8::from(s.keys[k as usize].tick_down)),
        Control::Mouse(m) => f32::from(u8::from(s.mouse[m as usize].tick_down)),
        Control::Button(b) => {
            let a = analog(s, b);
            if a >= 0.0 { a } else { f32::from(u8::from(s.pad[b as usize].tick_down)) }
        }
    }
}

fn assign(s: &mut State, control: Control) {
    let action = s.rebind_action.take();
    s.rebind_ended = true;
    let Some(data) = action.and_then(|a| s.actions.get_mut(a)).filter(|a| a.bound) else { return };
    data.controls.retain(|c| c.is_gamepad() != control.is_gamepad());
    data.controls.insert(0, control);
    crate::info!("'{}' is now {}", data.name, control.name());
}

fn process_replay(s: &mut State) {
    if s.playback_tick >= s.playback.ticks {
        s.replaying = false;
        return;
    }
    while s.playback_next < s.playback.changes.len() && s.playback.changes[s.playback_next].tick <= s.playback_tick {
        let change = s.playback.changes[s.playback_next];
        s.playback_next += 1;
        if change.action >= 0 && (change.action as usize) < s.playback_strength.len() {
            s.playback_strength[change.action as usize] = change.strength;
        }
    }
    s.playback_tick += 1;
}

// ---------------------------------------------------------------- actions

/// Gives an action its default controls. `name` identifies it in the saved controls file.
pub fn bind(action: impl ActionId, name: &str, controls: &[Control]) {
    let action = action.index();
    if action == usize::MAX {
        crate::error!("input::bind: the action is negative");
        return;
    }
    write(|s| {
        if s.actions.iter().enumerate().any(|(i, a)| a.bound && a.name == name && i != action) {
            crate::warn!("input::bind: two actions are called '{name}'; saved controls will mix them");
        }
        if action >= s.actions.len() {
            s.actions.resize(action + 1, ActionData::default());
        }
        let data = &mut s.actions[action];
        data.name = name.to_string();
        data.bound = true;
        data.defaults = controls.to_vec();
        data.controls = controls.to_vec();
    });
}

/// How much: 0..1 (sticks and triggers give values in between; keys give 0 or 1).
pub fn strength(action: impl ActionId) -> f32 {
    read(|s| find(s, action.index()).map_or(0.0, |a| a.strength))
}
pub fn down(action: impl ActionId) -> bool {
    strength(action) >= DOWN_THRESHOLD
}
pub fn pressed(action: impl ActionId) -> bool {
    read(|s| find(s, action.index()).is_some_and(|a| a.strength >= DOWN_THRESHOLD && a.previous < DOWN_THRESHOLD))
}
pub fn released(action: impl ActionId) -> bool {
    read(|s| find(s, action.index()).is_some_and(|a| a.strength < DOWN_THRESHOLD && a.previous >= DOWN_THRESHOLD))
}
/// -1..1 from two opposite actions: strength(positive) - strength(negative).
pub fn axis(negative: impl ActionId, positive: impl ActionId) -> f32 {
    strength(positive) - strength(negative)
}
/// Movement from four actions, length at most 1. +Y is down, like the screen.
pub fn axis2(left: impl ActionId, right: impl ActionId, up: impl ActionId, down: impl ActionId) -> Vec2 {
    let value = Vec2::new(axis(left, right), axis(up, down));
    let length = value.length();
    if length > 1.0 { value / length } else { value }
}
/// Holds an action down (true) or lets it go (false), whatever the devices say. For bots, tutorials, tests.
pub fn force(action: impl ActionId, down: bool) {
    write(|s| {
        if let Some(a) = s.actions.get_mut(action.index()).filter(|a| a.bound) {
            a.forced = down;
        }
    });
}
/// Takes the pointer away from the mouse, for bots, demos and tests: from now on mouse() is `position`
/// and the real mouse is ignored, until release_mouse.
pub fn force_mouse(position: Vec2) {
    write(|s| s.mouse_forced = true);
    detail::mouse_move_forced(position);
}
pub fn force_mouse_button(button: MouseButton, down: bool) {
    write(|s| s.mouse[button as usize].set(down));
}
pub fn release_mouse() {
    write(|s| s.mouse_forced = false);
}
pub fn mouse_forced() -> bool {
    read(|s| s.mouse_forced)
}

// ---------------------------------------------------------------- raw devices

pub fn key_down(key: Key) -> bool {
    read(|s| s.keys[key as usize].tick_down)
}
pub fn key_pressed(key: Key) -> bool {
    read(|s| s.keys[key as usize].pressed())
}
pub fn key_released(key: Key) -> bool {
    read(|s| s.keys[key as usize].released())
}
/// Mouse position in logical screen pixels.
pub fn mouse() -> Vec2 {
    read(|s| s.mouse_position)
}
/// Movement since the previous update, in logical pixels.
pub fn mouse_delta() -> Vec2 {
    read(|s| s.tick_mouse_delta)
}
/// Wheel turns since the previous update (positive: away from the player).
pub fn mouse_wheel() -> f32 {
    read(|s| s.tick_wheel)
}
pub fn mouse_down(button: MouseButton) -> bool {
    read(|s| s.mouse[button as usize].tick_down)
}
pub fn mouse_pressed(button: MouseButton) -> bool {
    read(|s| s.mouse[button as usize].pressed())
}
pub fn mouse_released(button: MouseButton) -> bool {
    read(|s| s.mouse[button as usize].released())
}
/// Sticks with the dead zone applied: 0 at rest, length at most 1.
pub fn left_stick() -> Vec2 {
    read(|s| stick(s, false))
}
pub fn right_stick() -> Vec2 {
    read(|s| stick(s, true))
}
pub fn button_down(button: Button) -> bool {
    read(|s| {
        let a = analog(s, button);
        if a >= 0.0 { a >= DOWN_THRESHOLD } else { s.pad[button as usize].tick_down }
    })
}
pub fn button_pressed(button: Button) -> bool {
    read(|s| analog(s, button) < 0.0 && s.pad[button as usize].pressed())
}
/// true after the player touched the gamepad, false after the keyboard or mouse (to show the right prompts).
pub fn using_gamepad() -> bool {
    read(|s| s.using_gamepad)
}
pub fn has_gamepad() -> bool {
    read(|s| s.has_gamepad)
}
/// Vibration of the gamepad in use; `low` and `high` motors in 0..1 (times the Vibration setting).
pub fn rumble(low: f32, high: f32, seconds: f32) {
    let scale = crate::settings::get().vibration;
    write(|s| s.rumble = Some((low * scale, high * scale, seconds)));
}

// ---------------------------------------------------------------- remapping

/// Waits for the next key, mouse button or gamepad control and binds it to the action, replacing the
/// action's controls of the same kind (keyboard and mouse, or gamepad). Escape cancels.
pub fn rebind(action: impl ActionId) {
    let action = action.index();
    write(|s| {
        if find(s, action).is_none() {
            crate::warn!("input::rebind: action {action} has no bind");
            return;
        }
        s.rebind_action = Some(action);
    });
}
pub fn is_rebinding() -> bool {
    read(|s| s.rebind_action.is_some())
}
pub fn cancel_rebind() {
    write(|s| {
        if s.rebind_action.is_some() {
            s.rebind_ended = true;
        }
        s.rebind_action = None;
    });
}

fn first_name(action: usize, gamepad: bool) -> String {
    read(|s| {
        find(s, action)
            .and_then(|a| a.controls.iter().find(|c| c.is_gamepad() == gamepad))
            .map_or("-".to_string(), |c| c.name().to_string())
    })
}

/// Name of the action's first keyboard/mouse control ("-" if none), for prompts.
pub fn key_name(action: impl ActionId) -> String {
    first_name(action.index(), false)
}
/// Name of the action's first gamepad control ("-" if none).
pub fn button_name(action: impl ActionId) -> String {
    first_name(action.index(), true)
}
pub fn controls(action: impl ActionId) -> Vec<Control> {
    read(|s| find(s, action.index()).map(|a| a.controls.clone()).unwrap_or_default())
}

/// The player's controls, as {"jump": ["Space", "Pad South"], ...}. Relative paths go to files::save_path.
/// false if the file does not exist yet (the defaults stay).
pub fn load_bindings(path: impl AsRef<Path>) -> bool {
    let Some(file) = crate::data::load::<BTreeMap<String, Vec<String>>>(path) else { return false };
    write(|s| {
        for action in s.actions.iter_mut().filter(|a| a.bound) {
            let Some(names) = file.get(&action.name) else { continue };
            action.controls = names
                .iter()
                .filter_map(|name| {
                    let c = Control::from_name(name);
                    if c.is_none() {
                        crate::warn!("controls: unknown control '{name}' for '{}'", action.name);
                    }
                    c
                })
                .collect();
        }
    });
    true
}

pub fn save_bindings(path: impl AsRef<Path>) -> bool {
    let file: BTreeMap<String, Vec<String>> = read(|s| {
        s.actions
            .iter()
            .filter(|a| a.bound)
            .map(|a| (a.name.clone(), a.controls.iter().map(|c| c.name().to_string()).collect()))
            .collect()
    });
    crate::data::save(path, &file)
}

/// Back to the controls given to bind.
pub fn reset_bindings() {
    write(|s| s.actions.iter_mut().for_each(|a| a.controls = a.defaults.clone()));
}

// ---------------------------------------------------------------- recording

pub fn start_recording() {
    write(|s| {
        s.record = InputRecording { actions: s.actions.iter().map(|a| a.name.clone()).collect(), ..Default::default() };
        s.recorded_strength = vec![0.0; s.actions.len()];
        s.recording = true;
    });
}
pub fn stop_recording() -> InputRecording {
    write(|s| {
        s.recording = false;
        std::mem::take(&mut s.record)
    })
}
pub fn is_recording() -> bool {
    read(|s| s.recording)
}
/// Plays a recording from the next update: actions come from it and the devices are ignored until it ends.
pub fn replay(recording: &InputRecording) {
    write(|s| {
        for (i, (recorded, action)) in recording.actions.iter().zip(&s.actions).enumerate() {
            if *recorded != action.name {
                crate::warn!("input::replay: action {i} was '{recorded}' when recorded and is '{}' now", action.name);
            }
        }
        s.playback = recording.clone();
        s.playback.changes.sort_by_key(|c| c.tick);
        s.playback_next = 0;
        s.playback_tick = 0;
        s.playback_strength = vec![0.0; s.actions.len()];
        s.replaying = true;
    });
}
pub fn is_replaying() -> bool {
    read(|s| s.replaying)
}
pub fn stop_replay() {
    write(|s| s.replaying = false);
}

/// Internal: what the window layer feeds in, and the per-frame view the UI reads.
pub mod detail {
    use super::*;

    pub fn reset() {
        write(|s| *s = State::default());
    }
    pub fn key(key: Key, down: bool) {
        if key == Key::Unknown {
            return;
        }
        write(|s| {
            s.keys[key as usize].set(down);
            if !down {
                return;
            }
            s.pending_keys.push(key);
            s.using_gamepad = false;
            if s.rebind_action.is_some() {
                if key == Key::Escape {
                    s.rebind_action = None;
                    s.rebind_ended = true;
                } else {
                    assign(s, Control::Key(key));
                }
            }
        });
    }
    pub fn key_repeat(key: Key) {
        if key != Key::Unknown {
            write(|s| s.pending_keys.push(key));
        }
    }
    pub fn text(utf8: &str) {
        write(|s| s.pending_text.push_str(utf8));
    }
    pub fn frame_text() -> String {
        read(|s| s.frame_text.clone())
    }
    pub fn frame_keys() -> Vec<Key> {
        read(|s| s.frame_keys.clone())
    }
    pub fn mouse_button(button: MouseButton, down: bool) {
        write(|s| {
            if s.mouse_forced {
                return;
            }
            s.mouse[button as usize].set(down);
            if !down {
                return;
            }
            s.using_gamepad = false;
            if s.rebind_action.is_some() {
                assign(s, Control::Mouse(button));
            }
        });
    }
    fn move_to(s: &mut State, position: Vec2) {
        let delta = position - s.mouse_position;
        s.pending_mouse_delta += delta;
        s.mouse_position = position;
        if delta.length_squared() > 4.0 {
            s.using_gamepad = false;
        }
    }
    /// Absolute position in logical pixels.
    pub fn mouse_move(position: Vec2) {
        write(|s| {
            if !s.mouse_forced {
                move_to(s, position);
            }
        });
    }
    pub(super) fn mouse_move_forced(position: Vec2) {
        write(|s| move_to(s, position));
    }
    pub fn mouse_wheel(amount: f32) {
        write(|s| {
            s.pending_wheel += amount;
            s.frame_pending_wheel += amount;
        });
    }
    /// Digital buttons only (not triggers or stick directions).
    pub fn pad_button(button: Button, down: bool) {
        write(|s| {
            if analog(s, button) >= 0.0 {
                return;
            }
            s.pad[button as usize].set(down);
            if !down {
                return;
            }
            s.using_gamepad = true;
            if s.rebind_action.is_some() {
                assign(s, Control::Button(button));
            }
        });
    }
    /// Sticks -1..1 (+Y down), triggers 0..1.
    pub fn pad_axis(axis: PadAxis, value: f32) {
        write(|s| {
            s.axes[axis as usize] = crate::math::clamp(value, -1.0, 1.0);
            for &b in &Button::ALL[Button::LeftTrigger as usize..] {
                if analog(s, b) < DOWN_THRESHOLD {
                    continue;
                }
                s.using_gamepad = true;
                if s.rebind_action.is_some() {
                    assign(s, Control::Button(b));
                }
                break;
            }
        });
    }
    pub fn pad_connected(connected: bool) {
        write(|s| {
            s.has_gamepad = connected;
            if !connected {
                s.axes = [0.0; 6];
                s.pad.iter_mut().for_each(|b| b.set(false));
                s.using_gamepad = false;
            }
        });
    }
    /// Once per frame, before the updates: the frame's view (the UI reads it in draw).
    pub fn frame() {
        write(|s| {
            s.keys.iter_mut().for_each(Digital::tick_frame);
            s.mouse.iter_mut().for_each(Digital::tick_frame);
            s.pad.iter_mut().for_each(Digital::tick_frame);
            s.frame_mouse_delta = s.mouse_position - s.frame_mouse_start;
            s.frame_mouse_start = s.mouse_position;
            s.frame_wheel = std::mem::take(&mut s.frame_pending_wheel);
            s.frame_rebind_ended = std::mem::take(&mut s.rebind_ended);
            s.frame_text = std::mem::take(&mut s.pending_text);
            s.frame_keys = std::mem::take(&mut s.pending_keys);
            s.analog_previous_frame = s.analog_frame;
            for (i, &b) in Button::ALL.iter().enumerate() {
                s.analog_frame[i] = analog(s, b) >= DOWN_THRESHOLD;
            }
        });
    }
    pub fn frame_down(control: Control) -> bool {
        read(|s| match control {
            Control::Key(k) => s.keys[k as usize].frame_down,
            Control::Mouse(m) => s.mouse[m as usize].frame_down,
            Control::Button(b) => {
                if analog(s, b) >= 0.0 { s.analog_frame[b as usize] } else { s.pad[b as usize].frame_down }
            }
        })
    }
    pub fn frame_pressed(control: Control) -> bool {
        read(|s| match control {
            Control::Key(k) => s.keys[k as usize].frame_edge,
            Control::Mouse(m) => s.mouse[m as usize].frame_edge,
            Control::Button(b) => {
                let i = b as usize;
                if analog(s, b) >= 0.0 { s.analog_frame[i] && !s.analog_previous_frame[i] } else { s.pad[i].frame_edge }
            }
        })
    }
    pub fn frame_mouse_delta() -> Vec2 {
        read(|s| s.frame_mouse_delta)
    }
    pub fn frame_wheel() -> f32 {
        read(|s| s.frame_wheel)
    }
    pub fn rebind_ended_this_frame() -> bool {
        read(|s| s.frame_rebind_ended)
    }
    /// The rumble asked for since the last call (the window layer plays it).
    pub fn take_rumble() -> Option<(f32, f32, f32)> {
        write(|s| s.rumble.take())
    }
    /// Before each update: everything since the previous one becomes this update's state.
    pub fn tick() {
        write(|s| {
            s.keys.iter_mut().for_each(Digital::tick);
            s.mouse.iter_mut().for_each(Digital::tick);
            s.pad.iter_mut().for_each(Digital::tick);
            s.tick_mouse_delta = std::mem::take(&mut s.pending_mouse_delta);
            s.tick_wheel = std::mem::take(&mut s.pending_wheel);
            if s.replaying {
                process_replay(s);
            }
            for i in 0..s.actions.len() {
                let previous = s.actions[i].strength;
                let strength = if s.replaying {
                    s.playback_strength.get(i).copied().unwrap_or(0.0)
                } else {
                    let a = &s.actions[i];
                    let mut v = a.controls.iter().fold(0.0f32, |m, &c| m.max(strength_of(s, c)));
                    if a.forced {
                        v = 1.0;
                    }
                    v
                };
                let a = &mut s.actions[i];
                a.previous = previous;
                a.strength = strength;
            }
            if s.recording {
                let tick = s.record.ticks;
                s.record.ticks += 1;
                s.recorded_strength.resize(s.actions.len(), 0.0);
                for i in 0..s.actions.len() {
                    let v = s.actions[i].strength;
                    if v == s.recorded_strength[i] {
                        continue;
                    }
                    s.recorded_strength[i] = v;
                    s.record.changes.push(InputChange { tick, action: i as i32, strength: v });
                }
            }
        });
    }
}
