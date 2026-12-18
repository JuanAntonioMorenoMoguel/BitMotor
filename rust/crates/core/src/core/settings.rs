//! The player's options, saved in settings.json (files::save_path). BitMotor reads the standard ones before
//! opening the window, so the game already starts in the right mode. A game adds its own by putting the
//! standard ones inside, flattened (the file stays one flat object, as in C++):
//!     #[derive(Serialize, Deserialize, Default, Clone)]
//!     #[serde(default)]
//!     struct MySettings {
//!         #[serde(flatten)]
//!         base: Settings,
//!         show_timer: bool,
//!     }
//!     bitmotor::game_settings!(MySettings, base);
//!
//!     settings::adopt::<MySettings>();             // in Game::start: reads settings.json into a MySettings
//!     settings::with(|s: &mut MySettings| s.base.fullscreen = true);
//!     settings::apply();                           // the window changes now
//!     settings::save();                            // only when the player confirms (an options menu)
//!     settings::reset();                           // back to the defaults (not saved until save)
//!
//! Without adopt, settings::get() gives the standard ones. window::set_fullscreen and set_vsync (Alt+Enter,
//! F11) update fullscreen and vsync too, without saving. Settings are for the main thread only.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::cell::{Cell, RefCell};

pub const FILE: &str = "settings.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    /// 0..1.
    pub master_volume: f32,
    pub music_volume: f32,
    pub sound_volume: f32,
    /// Applied at once. Their defaults come from the Config the first time the game runs.
    pub fullscreen: bool,
    pub v_sync: bool,
    /// 0..1: multiplies input::rumble.
    pub vibration: f32,
    /// 0..1: multiplies the camera shake.
    pub screen_shake: f32,
    /// false: softer white flashes, for players sensitive to them.
    pub flashes: bool,
    /// Multiplies the size of the text, rounded to whole pixels. 0.5..3.
    pub text_scale: f32,
    /// "en", "es"... (a file in lang/). Empty: the system language.
    pub language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            music_volume: 1.0,
            sound_volume: 1.0,
            fullscreen: DEFAULT_FULLSCREEN.with(Cell::get),
            v_sync: DEFAULT_VSYNC.with(Cell::get),
            vibration: 1.0,
            screen_shake: 1.0,
            flashes: true,
            text_scale: 1.0,
            language: String::new(),
        }
    }
}

/// A game's settings type: the standard Settings plus its own fields.
pub trait GameSettings: Serialize + DeserializeOwned + Default + Any {
    fn base(&self) -> &Settings;
    fn base_mut(&mut self) -> &mut Settings;
}

impl GameSettings for Settings {
    fn base(&self) -> &Settings {
        self
    }
    fn base_mut(&mut self) -> &mut Settings {
        self
    }
}

/// Implements GameSettings for a struct that keeps the standard Settings in a field.
#[macro_export]
macro_rules! game_settings {
    ($type:ty, $field:ident) => {
        impl $crate::settings::GameSettings for $type {
            fn base(&self) -> &$crate::settings::Settings {
                &self.$field
            }
            fn base_mut(&mut self) -> &mut $crate::settings::Settings {
                &mut self.$field
            }
        }
    };
}

trait AnySettings: Any {
    fn base(&self) -> &Settings;
    fn base_mut(&mut self) -> &mut Settings;
    fn save(&self) -> bool;
    fn reset(&mut self);
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: GameSettings> AnySettings for T {
    fn base(&self) -> &Settings {
        GameSettings::base(self)
    }
    fn base_mut(&mut self) -> &mut Settings {
        GameSettings::base_mut(self)
    }
    fn save(&self) -> bool {
        crate::data::save(FILE, self)
    }
    fn reset(&mut self) {
        *self = T::default();
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Box<dyn AnySettings>>> = const { RefCell::new(None) };
    static DEFAULT_FULLSCREEN: Cell<bool> = const { Cell::new(false) };
    static DEFAULT_VSYNC: Cell<bool> = const { Cell::new(true) };
    static ON_APPLY: RefCell<Vec<fn(&Settings)>> = const { RefCell::new(Vec::new()) };
}

fn read_file<T: GameSettings>() -> T {
    // First run, or a broken file (logged): defaults.
    crate::data::load::<T>(FILE).unwrap_or_default()
}

fn with_current<R>(f: impl FnOnce(&mut dyn AnySettings) -> R) -> R {
    CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        let current = c.get_or_insert_with(|| Box::new(Settings::default()));
        f(current.as_mut())
    })
}

/// Makes `T` the game's settings: reads settings.json into it (missing fields keep their defaults), applies
/// them.
pub fn adopt<T: GameSettings>() {
    let settings: T = read_file();
    CURRENT.with(|c| *c.borrow_mut() = Some(Box::new(settings)));
    apply();
}

/// A copy of the standard settings now.
pub fn get() -> Settings {
    with_current(|s| s.base().clone())
}

/// Settings::text_scale now, without copying the settings (text layout asks for it often).
pub fn text_scale() -> f32 {
    with_current(|s| s.base().text_scale)
}

/// Changes the standard settings (call apply to put them into effect).
pub fn edit<R>(f: impl FnOnce(&mut Settings) -> R) -> R {
    with_current(|s| f(s.base_mut()))
}

/// Runs `f` with the game's settings as `T`. Asking for a type that was not given to adopt is an error
/// (panics).
pub fn with<T: GameSettings, R>(f: impl FnOnce(&mut T) -> R) -> R {
    with_current(|s| match s.as_any_mut().downcast_mut::<T>() {
        Some(t) => f(t),
        None => {
            let name = std::any::type_name::<T>();
            crate::error!("settings::with::<{name}>: the settings in use are another type (settings::adopt::<{name}> in Game::start)");
            panic!("wrong settings type");
        }
    })
}

/// Puts the current values into effect: window mode, VSync, language; values out of range are corrected.
pub fn apply() {
    let snapshot = with_current(|s| {
        let b = s.base_mut();
        let c = |v: f32, lo: f32, hi: f32| crate::math::clamp(v, lo, hi);
        b.master_volume = c(b.master_volume, 0.0, 1.0);
        b.music_volume = c(b.music_volume, 0.0, 1.0);
        b.sound_volume = c(b.sound_volume, 0.0, 1.0);
        b.vibration = c(b.vibration, 0.0, 1.0);
        b.screen_shake = c(b.screen_shake, 0.0, 1.0);
        b.text_scale = c(b.text_scale, 0.5, 3.0);
        b.clone()
    });
    // The window and other modules (language, audio) listen.
    let hooks = ON_APPLY.with(|h| h.borrow().clone());
    for hook in hooks {
        hook(&snapshot);
    }
}

/// Writes settings.json. false if it fails (logged).
pub fn save() -> bool {
    with_current(|s| s.save())
}

/// Back to the defaults and applies them. The file keeps the old values until save.
pub fn reset() {
    with_current(|s| s.reset());
    apply();
}

/// Internal: for the game loop and other modules.
pub mod detail {
    use super::*;

    /// The defaults that come from the Config (fullscreen, vsync).
    pub fn set_defaults(fullscreen: bool, vsync: bool) {
        DEFAULT_FULLSCREEN.with(|c| c.set(fullscreen));
        DEFAULT_VSYNC.with(|c| c.set(vsync));
    }
    /// Reads the standard settings before the window opens (the game's own are read later by adopt).
    pub fn preload() {
        let settings: Settings = read_file();
        CURRENT.with(|c| *c.borrow_mut() = Some(Box::new(settings)));
    }
    /// Drops the current settings (tests, and the end of the game).
    pub fn forget() {
        CURRENT.with(|c| *c.borrow_mut() = None);
    }
    /// Called by apply with the standard settings (the window, the language, the audio register here).
    pub fn on_apply(hook: fn(&Settings)) {
        ON_APPLY.with(|h| {
            let mut h = h.borrow_mut();
            if !h.contains(&hook) {
                h.push(hook);
            }
        });
    }
    /// Writes fullscreen / vsync without saving (the window changed them).
    pub fn set_window_flags(fullscreen: bool, vsync: bool) {
        with_current(|s| {
            let b = s.base_mut();
            b.fullscreen = fullscreen;
            b.v_sync = vsync;
        });
    }
}
