//! RGBA colour with floats in [0, 1] (what the GPU expects). Alpha is straight, not premultiplied.
//!     let hurt = Color::hex(0xE53935);
//!     let ghost = colors::WHITE.with_alpha(0.5);
//!     let sky = colors::SKY_BLUE.lerp(colors::NAVY, night_amount);

use crate::math::Lerp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for Color {
    #[inline]
    fn default() -> Self {
        Color::new(0.0, 0.0, 0.0, 1.0)
    }
}

impl Color {
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }
    /// 0xRRGGBB, as in image editors: Color::hex(0xFF8800).
    #[inline]
    pub const fn hex(rgb: u32) -> Self {
        Self::hex_alpha(rgb, 1.0)
    }
    #[inline]
    pub const fn hex_alpha(rgb: u32, alpha: f32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: alpha,
        }
    }
    /// Text form, for data files: "#RRGGBB" or "#RRGGBBAA" ('#' optional, upper or lower case).
    #[inline]
    pub fn parse(text: &str) -> Option<Color> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        if !(digits.len() == 6 || digits.len() == 8) || !digits.is_ascii() {
            return None;
        }
        let mut bytes = [0u8, 0, 0, 255];
        for (i, byte) in bytes.iter_mut().take(digits.len() / 2).enumerate() {
            *byte = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self::bytes(bytes[0], bytes[1], bytes[2], bytes[3]))
    }
    /// Like parse, but invalid text logs a warning and gives magenta, so the mistake is visible on screen.
    #[inline]
    pub fn hex_text(text: &str) -> Color {
        Self::parse(text).unwrap_or_else(|| {
            crate::warn!("'{text}' is not a colour: use \"#RRGGBB\" or \"#RRGGBBAA\"");
            Color::new(1.0, 0.0, 1.0, 1.0)
        })
    }
    /// Bytes in 0..255.
    #[inline]
    pub const fn bytes(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
    }
    #[inline]
    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { a: alpha, ..self }
    }
    /// Mixes towards white by `amount` in [0, 1]. Alpha does not change.
    #[inline]
    pub fn lighter(self, amount: f32) -> Self {
        Self::new(self.r + (1.0 - self.r) * amount, self.g + (1.0 - self.g) * amount, self.b + (1.0 - self.b) * amount, self.a)
    }
    /// Mixes towards black by `amount` in [0, 1]. Alpha does not change.
    #[inline]
    pub fn darker(self, amount: f32) -> Self {
        Self::new(self.r * (1.0 - amount), self.g * (1.0 - amount), self.b * (1.0 - amount), self.a)
    }
    /// This colour when t = 0, `other` when t = 1 (all four channels).
    #[inline]
    pub fn lerp(self, o: Color, t: f32) -> Self {
        Self::new(self.r + (o.r - self.r) * t, self.g + (o.g - self.g) * t, self.b + (o.b - self.b) * t, self.a + (o.a - self.a) * t)
    }
    /// "#RRGGBBAA" with each channel clamped to [0, 1] and rounded.
    #[inline]
    pub fn to_hex(self) -> String {
        let b = |c: f32| (crate::math::clamp(c, 0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}{:02X}", b(self.r), b(self.g), b(self.b), b(self.a))
    }
    /// sRGB channel to linear light.
    #[inline]
    pub fn to_linear(self) -> Self {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        Self::new(f(self.r), f(self.g), f(self.b), self.a)
    }
    #[inline]
    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

impl Lerp for Color {
    #[inline]
    fn lerp(a: Color, b: Color, t: f32) -> Color {
        a.lerp(b, t)
    }
}

// Saved as "#RRGGBBAA" (also read from "#RRGGBB" or a list [r, g, b] / [r, g, b, a] of 0..1 floats), like the C++ Data.
impl Serialize for Color {
    #[inline]
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_hex().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Color {
    #[inline]
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Form {
            Text(String),
            List(Vec<f32>),
        }
        match Form::deserialize(d)? {
            Form::Text(t) => Color::parse(&t)
                .ok_or_else(|| serde::de::Error::custom("a colour like \"#RRGGBB\" or \"#RRGGBBAA\"")),
            Form::List(v) if v.len() == 3 || v.len() == 4 => {
                Ok(Color::new(v[0], v[1], v[2], v.get(3).copied().unwrap_or(1.0)))
            }
            Form::List(_) => Err(serde::de::Error::custom("a colour like \"#RRGGBB\" or [r, g, b, a]")),
        }
    }
}

pub const WHITE: Color = Color::hex(0xFFFFFF);
pub const BLACK: Color = Color::hex(0x000000);
pub const GRAY: Color = Color::hex(0x808080);
pub const LIGHT_GRAY: Color = Color::hex(0xC0C0C0);
pub const DARK_GRAY: Color = Color::hex(0x404040);
pub const SLATE: Color = Color::hex(0x708090);
pub const RED: Color = Color::hex(0xFF0000);
pub const DARK_RED: Color = Color::hex(0x8B0000);
pub const CRIMSON: Color = Color::hex(0xDC143C);
pub const MAROON: Color = Color::hex(0x800000);
pub const CORAL: Color = Color::hex(0xFF7F50);
pub const SALMON: Color = Color::hex(0xFA8072);
pub const ORANGE: Color = Color::hex(0xFFA500);
pub const AMBER: Color = Color::hex(0xFFBF00);
pub const GOLD: Color = Color::hex(0xFFD700);
pub const YELLOW: Color = Color::hex(0xFFFF00);
pub const LIME: Color = Color::hex(0x00FF00);
pub const GREEN: Color = Color::hex(0x008000);
pub const DARK_GREEN: Color = Color::hex(0x006400);
pub const OLIVE: Color = Color::hex(0x808000);
pub const MINT: Color = Color::hex(0x98FF98);
pub const PHOSPHOR: Color = Color::hex(0x33FF66);
pub const TEAL: Color = Color::hex(0x008080);
pub const TURQUOISE: Color = Color::hex(0x40E0D0);
pub const CYAN: Color = Color::hex(0x00FFFF);
pub const ICE: Color = Color::hex(0xC8F0FF);
pub const SKY_BLUE: Color = Color::hex(0x87CEEB);
pub const BLUE: Color = Color::hex(0x0000FF);
pub const NAVY: Color = Color::hex(0x000080);
pub const INDIGO: Color = Color::hex(0x4B0082);
pub const PURPLE: Color = Color::hex(0x800080);
pub const VIOLET: Color = Color::hex(0xEE82EE);
pub const LAVENDER: Color = Color::hex(0xE6E6FA);
pub const MAGENTA: Color = Color::hex(0xFF00FF);
pub const PINK: Color = Color::hex(0xFFC0CB);
pub const ROSE: Color = Color::hex(0xFF007F);
pub const BROWN: Color = Color::hex(0xA52A2A);
pub const TAN: Color = Color::hex(0xD2B48C);
pub const BEIGE: Color = Color::hex(0xF5F5DC);
/// Fully transparent black.
pub const TRANSPARENT: Color = Color::hex_alpha(0x000000, 0.0);
