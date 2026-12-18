//! The letters text is drawn with. BitMotor carries one pixel font (Font::pixel: 5x7 capitals, lower case,
//! Spanish and other western accents, ¿ ¡ ñ ç € …); a game can use the font of its own atlas instead, made of
//! one sprite per character called f_<codepoint> (f_65 is 'A'), or a TrueType or OpenType file drawn at one size.
//!
//!     let pixel = Font::pixel();
//!     let mine = Font::from_atlas(&atlas, &AtlasFontLayout::default());     // f_65, f_66...
//!     let body = Font::load("fonts/Inter.ttf", &TtfOptions { size: 12.0, ..Default::default() });
//!
//! A character the font lacks falls back to a close one (lower case to capitals, accented letters to the plain
//! letter, typographic dashes and quotes to ASCII); if there is none, it is skipped.

use super::pixel_font::GLYPHS;
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::{Atlas, Filter, Region, Texture};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::Path;
use std::rc::Rc;

const COLUMNS: usize = 16;
const CELL_WIDTH: usize = 5;
const CELL_HEIGHT: usize = 11;

/// How an atlas font is laid out, in pixels at size 1. The defaults match nyiengisprite's 5x7 fonts.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasFontLayout {
    /// Sprite names: prefix + the character's code in decimal.
    pub prefix: String,
    /// Distance from one character to the next. 0: each sprite's own width plus 1 (proportional fonts).
    pub advance: f32,
    /// Rows above the capitals in each sprite (room for accents): the sprite is drawn that much higher.
    pub top: f32,
    /// Height of the capitals, and distance from one line to the next.
    pub cap_height: f32,
    pub line_height: f32,
    /// Width of a space (0: the same as advance, or 4 in a proportional font).
    pub space: f32,
}

impl Default for AtlasFontLayout {
    fn default() -> Self {
        Self { prefix: "f_".into(), advance: 6.0, top: 2.0, cap_height: 7.0, line_height: 11.0, space: 0.0 }
    }
}

/// How a TrueType font is drawn: it is rasterised once, at `size` pixels, into a texture of its letters.
#[derive(Clone, Debug, PartialEq)]
pub struct TtfOptions {
    /// The font's size in pixels. TextStyle::size then enlarges it in whole steps, blocky: load it at the
    /// size you will draw it.
    pub size: f32,
    /// Soft edges. false: every pixel is on or off, for pixel fonts (load them at their design size).
    pub smooth: bool,
    /// Characters to rasterise besides ASCII, Latin-1, Latin Extended-A and typographic punctuation.
    pub extra: String,
}

impl Default for TtfOptions {
    fn default() -> Self {
        Self { size: 16.0, smooth: true, extra: String::new() }
    }
}

/// One letter of a font.
#[derive(Clone, Debug, Default)]
pub struct FontGlyph {
    pub image: Region,
    /// From the pen (top-left of the capitals, at size 1) to the image's top-left corner.
    pub offset: Vec2,
    pub advance: f32,
}

/// A cheap hash for characters (the default one is made to resist attacks, which a font does not need).
#[derive(Default)]
pub(crate) struct CharHasher(u64);

impl Hasher for CharHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (u64::from(n) ^ 0x9E37_79B9).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

#[derive(Debug, Default)]
pub(crate) struct FontData {
    pub glyphs: HashMap<char, FontGlyph, BuildHasherDefault<CharHasher>>,
    pub cap_height: f32,
    pub line_height: f32,
    pub space: f32,
}

/// The letter without its accent (lower and upper case kept); itself if it has none.
fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        'ý' | 'ÿ' => 'y',
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
        'È' | 'É' | 'Ê' | 'Ë' => 'E',
        'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'O',
        'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
        'Ñ' => 'N',
        'Ç' => 'C',
        'Ý' => 'Y',
        _ => c,
    }
}

fn upper(c: char) -> char {
    let code = c as u32;
    if c.is_ascii_lowercase() || ((0xE0..=0xFE).contains(&code) && code != 0xF7) {
        return char::from_u32(code - 32).unwrap_or(c);
    }
    c
}

/// Typography a small font rarely has.
fn punctuation(c: char) -> char {
    match c {
        '—' | '–' | '‒' | '−' => '-',
        '«' | '»' | '“' | '”' | '„' => '"',
        '‘' | '’' | '‚' => '\'',
        '…' => '.',
        '\u{A0}' => ' ',
        _ => c,
    }
}

/// The character a font without it can use instead (lower case -> capital, á -> a or A, — -> -); itself if none.
pub fn fallback(c: char) -> char {
    let p = punctuation(c);
    if p != c {
        return p;
    }
    let p = plain(c);
    if p != c {
        return p;
    }
    upper(c)
}

impl FontData {
    /// Looks the character up, then its fallbacks.
    pub fn find(&self, c: char) -> Option<&FontGlyph> {
        if let Some(g) = self.glyphs.get(&c) {
            return Some(g);
        }
        [plain(c), upper(c), upper(plain(c)), punctuation(c)].into_iter().find_map(|k| self.glyphs.get(&k))
    }
}

/// UTF-8 to characters (a Rust string is always valid UTF-8).
pub fn decode(text: &str) -> Vec<char> {
    text.chars().collect()
}

pub fn encode(text: &[char]) -> String {
    text.iter().collect()
}

struct PixelFont {
    data: Rc<FontData>,
    white: Region,
}

thread_local! {
    static PIXEL: PixelFont = build_pixel_font();
    static DEFAULT: RefCell<Font> = const { RefCell::new(Font(None)) };
}

/// The built-in font's texture: the glyphs in a grid (one pixel apart) and a 3x3 white block below them.
fn build_pixel_font() -> PixelFont {
    let rows = GLYPHS.len().div_ceil(COLUMNS);
    let width = COLUMNS * (CELL_WIDTH + 1);
    let height = rows * (CELL_HEIGHT + 1) + 3;
    let mut pixels = vec![0u8; width * height * 4];
    let mut set = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        pixels[at..at + 4].copy_from_slice(&[255; 4]);
    };
    for (i, (_, glyph_rows)) in GLYPHS.iter().enumerate() {
        let (cx, cy) = ((i % COLUMNS) * (CELL_WIDTH + 1), (i / COLUMNS) * (CELL_HEIGHT + 1));
        for (y, row) in glyph_rows.iter().enumerate() {
            for x in 0..CELL_WIDTH {
                if row & (0x10 >> x) != 0 {
                    set(cx + x, cy + y);
                }
            }
        }
    }
    for y in 0..3 {
        for x in 0..3 {
            set(x, rows * (CELL_HEIGHT + 1) + y);
        }
    }
    let texture = Texture::from_pixels(width as u32, height as u32, pixels, Filter::Nearest);
    let mut data = FontData { cap_height: 7.0, line_height: 11.0, space: 6.0, ..Default::default() };
    for (i, (c, _)) in GLYPHS.iter().enumerate() {
        let (cx, cy) = (((i % COLUMNS) * (CELL_WIDTH + 1)) as f32, ((i / COLUMNS) * (CELL_HEIGHT + 1)) as f32);
        data.glyphs.insert(
            *c,
            FontGlyph { image: texture.region(Rect::new(cx, cy, CELL_WIDTH as f32, CELL_HEIGHT as f32)), offset: Vec2::new(0.0, -2.0), advance: 6.0 },
        );
    }
    let white = texture.region(Rect::new(1.0, (rows * (CELL_HEIGHT + 1) + 1) as f32, 1.0, 1.0));
    PixelFont { data: Rc::new(data), white }
}

/// A white pixel inside the built-in font's texture: shapes use it, so text and shapes share one batch.
pub fn white_pixel() -> Region {
    PIXEL.with(|p| p.white.clone())
}

/// A font. Empty (the default): text uses Font::default_font() for it.
#[derive(Clone, Debug, Default)]
pub struct Font(pub(crate) Option<Rc<FontData>>);

impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Font {
    /// What an empty font draws with: Font::pixel() unless the game sets its own, so every TextStyle (and
    /// the UI) uses it without naming it.
    pub fn set_default(font: &Font) {
        DEFAULT.with(|d| *d.borrow_mut() = font.clone());
    }
    pub fn default_font() -> Font {
        let font = DEFAULT.with(|d| d.borrow().clone());
        if font.is_some() { font } else { Font::pixel() }
    }

    /// The built-in pixel font. Always available, also before the window opens.
    pub fn pixel() -> Font {
        Font(Some(PIXEL.with(|p| p.data.clone())))
    }

    /// A TrueType or OpenType font (relative paths: files::asset_path). Empty (and a log error) if it cannot be read.
    pub fn load(path: impl AsRef<Path>, options: &TtfOptions) -> Font {
        let path = path.as_ref();
        let full = bitmotor_core::files::asset_path(path);
        let Some(bytes) = bitmotor_core::files::read_bytes(&full) else {
            bitmotor_core::error!("Font::load: cannot read {}", path.display());
            return Font::default();
        };
        let font = Font::from_ttf(&bytes, options);
        if !font.is_some() {
            bitmotor_core::error!("Font::load: {} is not a font BitMotor can read", path.display());
        }
        font
    }

    /// The same from the file's bytes (a font embedded in the executable).
    pub fn from_ttf(bytes: &[u8], options: &TtfOptions) -> Font {
        let baked = match super::ttf::bake_ttf(bytes, options) {
            Ok(baked) => baked,
            Err(error) => {
                bitmotor_core::error!("Font::from_ttf: {error}");
                return Font::default();
            }
        };
        let texture = Texture::from_pixels(baked.width as u32, baked.height as u32, baked.pixels, Filter::Nearest);
        let mut data = FontData { cap_height: baked.cap_height, line_height: baked.line_height, space: baked.space, ..Default::default() };
        for glyph in baked.glyphs {
            data.glyphs.insert(glyph.character, FontGlyph { image: texture.region(glyph.area), offset: glyph.offset, advance: glyph.advance });
        }
        Font(Some(Rc::new(data)))
    }

    /// A font from the sprites of an atlas. Empty (and a log warning) if the atlas has none of them.
    pub fn from_atlas(atlas: &Atlas, layout: &AtlasFontLayout) -> Font {
        let mut data = FontData { cap_height: layout.cap_height, line_height: layout.line_height, ..Default::default() };
        for name in atlas.names() {
            let Some(code) = name.strip_prefix(&layout.prefix) else { continue };
            if code.is_empty() || !code.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Some(c) = code.parse::<u32>().ok().and_then(char::from_u32) else { continue };
            let image = atlas.sprite(&name);
            let advance = if layout.advance > 0.0 { layout.advance } else { image.size().x + 1.0 };
            data.glyphs.insert(c, FontGlyph { image, offset: Vec2::new(0.0, -layout.top), advance });
        }
        if data.glyphs.is_empty() {
            bitmotor_core::warn!("Font::from_atlas: the atlas has no sprites called {}<code>", layout.prefix);
            return Font::default();
        }
        data.space = if layout.space > 0.0 {
            layout.space
        } else if layout.advance > 0.0 {
            layout.advance
        } else {
            4.0
        };
        Font(Some(Rc::new(data)))
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    /// The data this font draws with (the default font's when it is empty).
    pub(crate) fn data(&self) -> Rc<FontData> {
        match &self.0 {
            Some(d) => d.clone(),
            None => Font::default_font().0.expect("the pixel font"),
        }
    }

    /// True if the font can draw the character (directly or through its fallback).
    pub fn has(&self, c: char) -> bool {
        c == ' ' || self.data().find(c).is_some()
    }
    /// Pixels at size 1.
    pub fn cap_height(&self) -> f32 {
        self.data().cap_height
    }
    pub fn line_height(&self) -> f32 {
        self.data().line_height
    }
}
