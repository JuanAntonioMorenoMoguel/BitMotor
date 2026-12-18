//! TrueType and OpenType fonts, rasterised once at one size (ab_glyph) into an image of letters.
//! Sizes follow stb_truetype's "pixel height" (ascent - descent), as the C++ version did.

use super::font::TtfOptions;
use ab_glyph::{Font as _, FontRef, PxScale};
use bitmotor_core::math::{Rect, Vec2};

const ATLAS_WIDTH: usize = 512;

/// One rasterised letter: where it is in the image and how it sits on the pen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakedGlyph {
    pub character: char,
    pub area: Rect,
    pub offset: Vec2,
    pub advance: f32,
}

/// A TrueType font rasterised: its letters packed in one RGBA image (white, the coverage in alpha) and where
/// each one is. Kept apart from the texture so the tests can check it without a GPU.
#[derive(Clone, Debug, Default)]
pub struct BakedFont {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub glyphs: Vec<BakedGlyph>,
    pub cap_height: f32,
    pub line_height: f32,
    pub space: f32,
}

/// What every TTF font carries: ASCII, Latin-1, Latin Extended-A and the usual typography.
fn character_set(extra: &str) -> Vec<char> {
    let mut set: Vec<char> = (0x21u32..=0x7E).chain(0xA1..=0x17F).filter_map(char::from_u32).collect();
    set.extend("‐‒–—―‘’‚“”„†‡•…‰‹›€™−".chars());
    set.extend(extra.chars().filter(|&c| c as u32 > 0x20));
    set.sort_unstable();
    set.dedup();
    set
}

struct Pending {
    character: char,
    x0: i32,
    y0: i32,
    width: usize,
    height: usize,
    advance: f32,
    coverage: Vec<u8>,
}

/// Rasterises the font; Err says why if the bytes are not a font it can read.
pub fn bake_ttf(bytes: &[u8], options: &TtfOptions) -> Result<BakedFont, String> {
    if bytes.len() < 12 {
        return Err("not a font file".into());
    }
    let font = FontRef::try_from_slice_and_index(bytes, 0).map_err(|_| "not a TrueType or OpenType font BitMotor can read".to_string())?;
    let size = options.size.max(1.0);
    let height_unscaled = font.ascent_unscaled() - font.descent_unscaled();
    if height_unscaled <= 0.0 {
        return Err("the font has no height".into());
    }
    let scale = size / height_unscaled;
    let px = PxScale::from(size);
    let (ascent, descent, gap) = (font.ascent_unscaled(), font.descent_unscaled(), font.line_gap_unscaled());

    // The capitals: where the top of 'H' is (from the baseline) and how tall it is.
    let mut cap_top = -(ascent * scale * 0.7).round();
    let mut cap = -cap_top;
    let h = font.glyph_id('H');
    if h.0 != 0 {
        if let Some(outline) = font.outline_glyph(h.with_scale(px)) {
            let b = outline.px_bounds();
            if b.max.y > b.min.y {
                cap_top = b.min.y;
                cap = b.max.y - b.min.y;
            }
        }
    }
    let cap_height = cap.max(1.0);
    let line_height = ((ascent - descent + gap) * scale).round().max(cap_height + 1.0);
    let space = (font.h_advance_unscaled(font.glyph_id(' ')) * scale).round().max(1.0);

    let mut pending = Vec::new();
    for c in character_set(&options.extra) {
        let id = font.glyph_id(c);
        if id.0 == 0 {
            continue; // the font does not have it: Text falls back to a close one
        }
        let advance = (font.h_advance_unscaled(id) * scale).round();
        let mut glyph = Pending { character: c, x0: 0, y0: 0, width: 0, height: 0, advance, coverage: Vec::new() };
        if let Some(outline) = font.outline_glyph(id.with_scale(px)) {
            let b = outline.px_bounds();
            glyph.x0 = b.min.x as i32;
            glyph.y0 = b.min.y as i32;
            glyph.width = (b.max.x - b.min.x).max(0.0) as usize;
            glyph.height = (b.max.y - b.min.y).max(0.0) as usize;
            if glyph.width > 0 && glyph.height > 0 {
                glyph.coverage = vec![0; glyph.width * glyph.height];
                let (w, hgt) = (glyph.width, glyph.height);
                let coverage = &mut glyph.coverage;
                outline.draw(|x, y, v| {
                    let (x, y) = (x as usize, y as usize);
                    if x < w && y < hgt {
                        coverage[y * w + x] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
            }
        }
        pending.push(glyph);
    }
    if pending.is_empty() {
        return Err("the font has none of the characters BitMotor draws".into());
    }

    // Shelves, tallest letters first, one pixel apart. A letter with no pixels keeps an empty area.
    let mut order: Vec<usize> = (0..pending.len()).collect();
    order.sort_by(|&a, &b| pending[b].height.cmp(&pending[a].height));
    let mut places = vec![(0usize, 0usize); pending.len()];
    let (mut x, mut y, mut shelf) = (1usize, 1usize, 0usize);
    for &i in &order {
        let g = &pending[i];
        if g.width == 0 || g.height == 0 {
            continue;
        }
        if x + g.width + 1 > ATLAS_WIDTH {
            x = 1;
            y += shelf + 1;
            shelf = 0;
        }
        places[i] = (x, y);
        x += g.width + 1;
        shelf = shelf.max(g.height);
    }
    let width = ATLAS_WIDTH;
    let height = (y + shelf + 1).max(2);
    let mut pixels = vec![0u8; width * height * 4];
    let mut glyphs = Vec::with_capacity(pending.len());
    for (i, g) in pending.iter().enumerate() {
        // From the pen (top-left of the capitals) to the image: the box is measured from the baseline.
        let mut baked = BakedGlyph { character: g.character, advance: g.advance, offset: Vec2::new(g.x0 as f32, g.y0 as f32 - cap_top), ..Default::default() };
        if g.width > 0 && g.height > 0 {
            let (px, py) = places[i];
            baked.area = Rect::new(px as f32, py as f32, g.width as f32, g.height as f32);
            for gy in 0..g.height {
                for gx in 0..g.width {
                    let mut coverage = g.coverage[gy * g.width + gx];
                    if !options.smooth {
                        coverage = if coverage >= 128 { 255 } else { 0 };
                    }
                    let at = ((py + gy) * width + px + gx) * 4;
                    pixels[at..at + 4].copy_from_slice(&[255, 255, 255, coverage]);
                }
            }
        }
        glyphs.push(baked);
    }
    Ok(BakedFont { width, height, pixels, glyphs, cap_height, line_height, space })
}
