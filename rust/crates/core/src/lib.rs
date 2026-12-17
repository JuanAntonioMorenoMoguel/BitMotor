//! BitMotor core: Math, Colors, Core and (feature `render`) Render.
//! Modules are used as functions (`input::pressed`, `time::delta`): there are no managers to pass around.

pub mod colors;
pub mod math;
#[path = "core/mod.rs"]
mod core_modules;

pub use colors::Color;
pub use core_modules::*;
