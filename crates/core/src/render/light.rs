//! 2D lighting and screen effects. Lighting is off until the game turns it on; then the World layer is lit by
//! the ambient colour and the lights drawn this frame, following the normal maps. Background, Glow, Overlay and
//! Hud are never lit.
//!     lighting::enable(true);
//!     lighting::set_ambient(Color::hex(0x202840));
//!     lighting::set_bloom(0.6, 0.8);
//!     light::draw(&Light2D { position: torch, radius: 90.0, color: colors::AMBER, ..Default::default() });
//!     light::set_effects(ScreenEffects { vignette: 0.35, grain: 0.03, ..Default::default() });
//!     light::flash(colors::WHITE, 0.2);

use super::camera::{current_camera, Camera2D};
use crate::colors::{self, Color};
use crate::math::{clamp, Vec2};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light2D {
    /// World pixels (moves with the camera).
    pub position: Vec2,
    /// Height above the floor, in pixels: low lights graze the normal maps, high ones light them evenly.
    pub height: f32,
    /// Reach in pixels: full at the centre, nothing at the edge.
    pub radius: f32,
    pub color: Color,
    pub intensity: f32,
}

impl Default for Light2D {
    fn default() -> Self {
        Self { position: Vec2::ZERO, height: 24.0, radius: 64.0, color: colors::WHITE, intensity: 1.0 }
    }
}

/// The screen effects, applied to everything below the Hud. All off by default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenEffects {
    /// Darkens the corners (0..1).
    pub vignette: f32,
    /// Film grain (0..0.1 is plenty).
    pub grain: f32,
    /// Colour fringes towards the edges, in pixels.
    pub aberration: f32,
    /// 0 grey, 1 as drawn, above 1 more saturated.
    pub saturation: f32,
}

impl Default for ScreenEffects {
    fn default() -> Self {
        Self { vignette: 0.0, grain: 0.0, aberration: 0.0, saturation: 1.0 }
    }
}

/// How the HDR scene becomes screen colours. Soft: linear up to 0.8 and a gentle shoulder, only while lighting
/// is on. Filmic: the ACES curve, always.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToneMap {
    #[default]
    Soft,
    Filmic,
}

/// What the light shader reads for each light (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LightInstance {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub radius: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub unused: f32,
}

pub(crate) struct State {
    pub on: bool,
    pub ambient: Color,
    pub stepped: bool,
    pub bloom: f32,
    pub bloom_threshold: f32,
    pub tone: ToneMap,
    pub exposure: f32,
    pub effects: ScreenEffects,
    pub lights: Vec<LightInstance>,
    pub flash_tint: Color,
    pub flash_left: f32,
    pub flash_length: f32,
}

thread_local! {
    pub(crate) static STATE: RefCell<State> = RefCell::new(State {
        on: false,
        ambient: Color::hex(0x3A4055),
        stepped: false,
        bloom: 0.0,
        bloom_threshold: 0.8,
        tone: ToneMap::Soft,
        exposure: 1.0,
        effects: ScreenEffects::default(),
        lights: Vec::new(),
        flash_tint: colors::WHITE,
        flash_left: 0.0,
        flash_length: 0.0,
    });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Lights this frame's World layer (only while lighting is on).
pub fn draw(light: &Light2D) {
    if light.radius <= 0.0 || light.intensity <= 0.0 {
        return;
    }
    let instance = make_light(light, &current_camera());
    with(|s| s.lights.push(instance));
}
pub fn set_effects(effects: ScreenEffects) {
    with(|s| s.effects = effects);
}
pub fn effects() -> ScreenEffects {
    with(|s| s.effects)
}
/// Covers the screen (below the Hud) with `color`, fading out in `seconds`. Does nothing when the player
/// turned flashes off (Settings::flashes).
pub fn flash(color: Color, seconds: f32) {
    if !crate::settings::get().flashes || seconds <= 0.0 {
        return;
    }
    with(|s| {
        s.flash_tint = color;
        s.flash_length = seconds;
        s.flash_left = seconds;
    });
}

pub(crate) fn make_light(light: &Light2D, camera: &Camera2D) -> LightInstance {
    let at = camera.to_screen(light.position);
    LightInstance {
        x: at.x,
        y: at.y,
        height: light.height * camera.zoom,
        radius: light.radius * camera.zoom,
        r: light.color.r * light.intensity,
        g: light.color.g * light.intensity,
        b: light.color.b * light.intensity,
        unused: 0.0,
    }
}
pub(crate) fn clear_lights() {
    with(|s| s.lights.clear());
}
pub(crate) fn flash_color() -> Color {
    with(|s| s.flash_tint)
}
pub(crate) fn flash_amount() -> f32 {
    with(|s| if s.flash_length > 0.0 { clamp(s.flash_left / s.flash_length, 0.0, 1.0) * s.flash_tint.a } else { 0.0 })
}
pub(crate) fn advance_flash(seconds: f32) {
    with(|s| {
        s.flash_left = (s.flash_left - seconds).max(0.0);
        if s.flash_left <= 0.0 {
            s.flash_length = 0.0;
        }
    });
}

/// Lighting switches.
pub mod lighting {
    use super::*;
    pub fn enable(on: bool) {
        with(|s| s.on = on);
    }
    pub fn enabled() -> bool {
        with(|s| s.on)
    }
    /// The light everything gets without any lamp. Dark blue-grey by default.
    pub fn set_ambient(ambient: Color) {
        with(|s| s.ambient = ambient);
    }
    pub fn ambient() -> Color {
        with(|s| s.ambient)
    }
    /// Bands of light with ordered dithering instead of smooth gradients (suits pixel art).
    pub fn set_stepped(stepped: bool) {
        with(|s| s.stepped = stepped);
    }
    pub fn stepped() -> bool {
        with(|s| s.stepped)
    }
    /// Glow around bright pixels: 0 turns it off. `threshold`: how bright a pixel must be to glow (0.8).
    pub fn set_bloom(strength: f32, threshold: f32) {
        with(|s| {
            s.bloom = strength.max(0.0);
            s.bloom_threshold = threshold;
        });
    }
    pub fn bloom() -> f32 {
        with(|s| s.bloom)
    }
    pub fn bloom_threshold() -> f32 {
        with(|s| s.bloom_threshold)
    }
    pub fn set_tone_map(tone: ToneMap) {
        with(|s| s.tone = tone);
    }
    pub fn tone() -> ToneMap {
        with(|s| s.tone)
    }
    /// Multiplies the whole scene before the tone curve (1: as it is; 2: one stop brighter).
    pub fn set_exposure(exposure: f32) {
        with(|s| s.exposure = exposure.max(0.0));
    }
    pub fn exposure() -> f32 {
        with(|s| s.exposure)
    }
}
