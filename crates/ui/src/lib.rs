//! BitMotor's Text and UI: fonts (the built-in pixel font, atlas fonts and TrueType), text layout with
//! rich markup, translations and numbers in the player's language, the immediate-mode widgets and their
//! JavaFX-like look (ui::jfx).
pub mod text;
pub mod ui;

pub use text::{tr, Align, Font, Glyph, TextStyle, Typewriter};

/// Adds the UI to the game loop (before bitmotor_core::run): it reads the input before the scenes draw
/// and draws the tooltip and the popups after Game::draw.
pub fn install() {
    bitmotor_core::add_module(ui::Module);
}
