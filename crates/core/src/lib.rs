//! BitMotor core: Math, Colors, Core and (feature `render`) Render.
//! Modules are used as functions (`input::pressed`, `time::delta`): there are no managers to pass around.

pub mod colors;
pub mod math;
#[cfg(feature = "render")]
pub mod render;
#[path = "core/mod.rs"]
mod core_modules;

pub use colors::Color;
/// The egui the debug panel uses (feature "debug").
#[cfg(feature = "debug")]
pub use egui;
pub use core_modules::*;
