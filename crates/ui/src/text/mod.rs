//! Drawing text. Positions are the top-left corner of the capitals (Align moves it to the centre or the
//! right end of each line); text is UTF-8 and "\n" starts a new line.
//!
//!     text::draw("SCORE", vec2(4.0, 4.0), &TextStyle::default());
//!     text::draw("PAUSED", screen::center(), &TextStyle { size: 2, align: Align::Center, shadow: colors::BLACK, ..Default::default() });
//!     let height = text::paragraph(description, vec2(10.0, 40.0), 200.0, &style);   // wrapped to 200 pixels
//!     text::rich("[gold]100[/] coins, [red][shake]hurry[/][/]!", vec2(10.0, 80.0), &style, 0.0);
//!
//! Text is drawn in the Hud layer unless the style says otherwise. Settings::text_scale multiplies every
//! size, rounded to whole pixels so letters stay crisp.
mod font;
mod language;
mod layout;
mod pixel_font;
mod ttf;

pub use font::{AtlasFontLayout, Font, TtfOptions};
pub use language::{clock, language, language_name, languages, number, percent, set_language, short_number, tr, tr_with, LanguageChanged};
pub use layout::{
    draw, draw_glyphs, draw_typewriter, layout, measure, paragraph, rich, rich_layout, set_translator, strip, wrap, Align, Glyph,
    TextStyle, Typewriter,
};

/// Internal: for the UI and the tests.
pub mod detail {
    pub use super::font::{decode, encode, fallback, white_pixel, FontGlyph};
    pub use super::language::set_language_folder;
    pub use super::ttf::{bake_ttf, BakedFont, BakedGlyph};
}
