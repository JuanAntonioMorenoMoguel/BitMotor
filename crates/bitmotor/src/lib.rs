//! BitMotor: a library to make simple games. One crate to depend on; each part is a feature.
//!     use bitmotor::prelude::*;
//!
//!     struct MyGame;
//!     impl Game for MyGame {
//!         fn update(&mut self, dt: f32) { if input::pressed(Key::Escape) { bitmotor::quit(); } }
//!     }
//!     fn main() { std::process::exit(bitmotor::run(Config { title: "My game".into(), ..Default::default() }, MyGame)); }
//!
//! Modules are used as functions (`input::pressed`, `time::delta`, `music::play`): there are no managers to
//! pass around. run adds the UI, the audio and the platform to the loop when their features are on.
pub use bitmotor_core::*;

#[cfg(feature = "ui")]
pub use bitmotor_ui::{text, tr, ui, Align, Font, Glyph, TextStyle, Typewriter};

#[cfg(feature = "audio")]
pub use bitmotor_audio as audio;
#[cfg(feature = "audio")]
pub use bitmotor_audio::{music, synth, Bus, Instrument, MusicState, Song, SongPosition, Sound};

#[cfg(feature = "platform")]
pub use bitmotor_platform as platform;

/// Runs the game until it quits, with every part that is on (UI, audio, platform). Returns the exit code.
pub fn run(config: Config, game: impl Game) -> i32 {
    install();
    bitmotor_core::run(config, game)
}

/// Runs the game drawing with a CustomRenderer (render::gpu), with every part that is on.
pub fn run_with_renderer<R: render::gpu::CustomRenderer>(config: Config, game: impl Game, renderer: R) -> i32 {
    install();
    bitmotor_core::run_with_renderer(config, game, renderer)
}

fn install() {
    #[cfg(feature = "ui")]
    bitmotor_ui::install();
    #[cfg(feature = "audio")]
    bitmotor_audio::install();
    #[cfg(feature = "platform")]
    bitmotor_platform::install();
}

/// What most games use, in one import.
pub mod prelude {
    pub use bitmotor_core::colors::{self, Color};
    pub use bitmotor_core::math::{self, ease, vec2, vec3, vec4, Circle, Mat4, Quat, Random, Rect, Tween, Vec2, Vec3, Vec4};
    pub use bitmotor_core::render::{self, Camera2D, Layer, Sprite2D, Texture};
    pub use bitmotor_core::{data, events, files, input, scenes, screen, services, settings, tasks, time, window};
    pub use bitmotor_core::{Config, Game, Settings, Subscription, Task};

    #[cfg(feature = "ui")]
    pub use bitmotor_ui::{text, tr, ui, Align, Font, TextStyle};

    #[cfg(feature = "audio")]
    pub use bitmotor_audio::{music, synth, Bus, Song, Sound};

    #[cfg(feature = "platform")]
    pub use bitmotor_platform as platform;
}
