//! BitMotor's Text and UI: fonts (the built-in pixel font, atlas fonts and TrueType), text layout with
//! rich markup, translations and numbers in the player's language, and the immediate-mode widgets.
pub mod text;
pub mod ui;

pub use text::{tr, Align, Font, Glyph, TextStyle, Typewriter};
