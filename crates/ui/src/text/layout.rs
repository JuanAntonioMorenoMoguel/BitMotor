//! Laying text out (lines, wrapping, alignment, rich markup) and drawing it as sprites.

use super::font::{Font, FontData};
use bitmotor_core::colors::{self, Color};
use bitmotor_core::math::{noise_1d, Vec2};
use bitmotor_core::render::{sprite, Layer, Region, Sprite2D};
use bitmotor_core::{settings, time};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Empty: Font::default_font() (Font::pixel() unless the game sets another).
    pub font: Font,
    /// Whole steps: 2 doubles every pixel of the font.
    pub size: i32,
    pub color: Color,
    pub align: Align,
    /// A copy one pixel (times size) down and right in this colour, behind the text. Transparent: none.
    pub shadow: Color,
    /// A one-pixel border around every letter in this colour. Transparent: none.
    pub outline: Color,
    /// Distance between lines, in pixels at size 1. 0: the font's.
    pub line_height: f32,
    pub layer: Layer,
    pub depth: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: Font::default(),
            size: 1,
            color: colors::WHITE,
            align: Align::Left,
            shadow: colors::TRANSPARENT,
            outline: colors::TRANSPARENT,
            line_height: 0.0,
            layer: Layer::Hud,
            depth: 0.0,
        }
    }
}

/// One letter placed by layout: everything a renderer needs to draw it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph {
    pub character: char,
    /// The font's image for it.
    pub image: Region,
    /// Where the top-left corner of image goes (screen pixels, or world pixels outside the Hud).
    pub position: Vec2,
    /// How much image is enlarged (the style's size after Settings::text_scale).
    pub scale: f32,
    pub color: Color,
    /// Its place in the text (counting characters, not bytes; markup does not count) and its line.
    pub index: i32,
    pub line: i32,
}

const WAVE: u8 = 1;
const SHAKE: u8 = 2;

/// One character with what the markup said about it.
#[derive(Clone, Copy)]
struct Letter {
    c: char,
    color: Color,
    effects: u8,
}

/// The style's size after the player's text_scale, in whole steps.
fn scale_of(style: &TextStyle) -> f32 {
    (style.size.max(1) as f32 * settings::text_scale()).round().max(1.0)
}

fn line_step(style: &TextStyle, font: &FontData) -> f32 {
    if style.line_height > 0.0 { style.line_height } else { font.line_height }
}

type Translator = Rc<dyn Fn(&str) -> String>;

thread_local! {
    static TRANSLATOR: RefCell<Option<Translator>> = const { RefCell::new(None) };
}

/// Games written in their own language that translate by the original text (gettext style) instead of by
/// keys: every plain text that draw, measure, wrap, layout, paragraph and the UI widgets show goes through
/// `translate` first. Rich markup is left as it is. None: no translation.
pub fn set_translator(translate: Option<Box<dyn Fn(&str) -> String>>) {
    TRANSLATOR.with(|t| *t.borrow_mut() = translate.map(|f| Rc::from(f) as Translator));
}

fn plain_letters(text: &str, color: Color) -> Vec<Letter> {
    let translator = TRANSLATOR.with(|t| t.borrow().clone());
    let translated;
    let text = match translator {
        Some(f) if !text.is_empty() => {
            translated = f(text);
            translated.as_str()
        }
        _ => text,
    };
    text.chars().map(|c| Letter { c, color, effects: 0 }).collect()
}

/// Every colors:: name, lower case.
const NAMED: &[(&str, Color)] = &[
    ("white", colors::WHITE),
    ("black", colors::BLACK),
    ("gray", colors::GRAY),
    ("grey", colors::GRAY),
    ("lightgray", colors::LIGHT_GRAY),
    ("darkgray", colors::DARK_GRAY),
    ("slate", colors::SLATE),
    ("red", colors::RED),
    ("darkred", colors::DARK_RED),
    ("crimson", colors::CRIMSON),
    ("maroon", colors::MAROON),
    ("coral", colors::CORAL),
    ("salmon", colors::SALMON),
    ("orange", colors::ORANGE),
    ("amber", colors::AMBER),
    ("gold", colors::GOLD),
    ("yellow", colors::YELLOW),
    ("lime", colors::LIME),
    ("green", colors::GREEN),
    ("darkgreen", colors::DARK_GREEN),
    ("olive", colors::OLIVE),
    ("mint", colors::MINT),
    ("phosphor", colors::PHOSPHOR),
    ("teal", colors::TEAL),
    ("turquoise", colors::TURQUOISE),
    ("cyan", colors::CYAN),
    ("ice", colors::ICE),
    ("skyblue", colors::SKY_BLUE),
    ("blue", colors::BLUE),
    ("navy", colors::NAVY),
    ("indigo", colors::INDIGO),
    ("purple", colors::PURPLE),
    ("violet", colors::VIOLET),
    ("lavender", colors::LAVENDER),
    ("magenta", colors::MAGENTA),
    ("pink", colors::PINK),
    ("rose", colors::ROSE),
    ("brown", colors::BROWN),
    ("tan", colors::TAN),
    ("beige", colors::BEIGE),
    ("transparent", colors::TRANSPARENT),
];

/// A colour tag: a name (spaces, '-' and '_' ignored, any case) or #RRGGBB / #RRGGBBAA.
pub(crate) fn parse_color(tag: &str) -> Option<Color> {
    if let Some(digits) = tag.strip_prefix('#') {
        if (digits.len() == 6 || digits.len() == 8) && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Color::parse(tag);
        }
        return None;
    }
    let mut name = String::new();
    for c in tag.chars() {
        if matches!(c, ' ' | '-' | '_') {
            continue;
        }
        if !c.is_ascii() {
            return None;
        }
        name.push(c.to_ascii_lowercase());
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// Reads Rich markup. Each tag opens a colour or an effect; [/] closes the last one.
fn rich_letters(markup: &str, base: Color) -> Vec<Letter> {
    // (is a colour, the colour, the effect)
    let mut stack: Vec<(bool, Color, u8)> = Vec::new();
    let current = |stack: &[(bool, Color, u8)], c: char| {
        let mut letter = Letter { c, color: base, effects: 0 };
        for &(is_color, value, effect) in stack {
            if is_color {
                letter.color = value.with_alpha(value.a * base.a);
            }
            letter.effects |= effect;
        }
        letter
    };
    let text: Vec<char> = markup.chars().collect();
    let mut letters = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if c == '[' {
            if text.get(i + 1) == Some(&'[') {
                letters.push(current(&stack, '['));
                i += 2;
                continue;
            }
            if let Some(close) = text[i + 1..].iter().position(|&k| k == ']').map(|p| p + i + 1) {
                let tag: String = text[i + 1..close].iter().collect();
                let known = match tag.as_str() {
                    "/" => {
                        stack.pop();
                        true
                    }
                    "wave" => {
                        stack.push((false, colors::WHITE, WAVE));
                        true
                    }
                    "shake" => {
                        stack.push((false, colors::WHITE, SHAKE));
                        true
                    }
                    _ => match parse_color(&tag) {
                        Some(color) => {
                            stack.push((true, color, 0));
                            true
                        }
                        None => false,
                    },
                };
                if known {
                    i = close + 1;
                    continue;
                }
            }
        }
        letters.push(current(&stack, c));
        i += 1;
    }
    letters
}

fn advance_of(font: &FontData, c: char) -> f32 {
    if c == ' ' {
        return font.space;
    }
    font.find(c).map_or(0.0, |g| g.advance)
}

/// Width of a line at size 1: up to the right edge of its last visible letter.
fn line_width(font: &FontData, letters: &[Letter]) -> f32 {
    let (mut pen, mut right) = (0.0f32, 0.0f32);
    for l in letters {
        if l.c != ' ' {
            if let Some(g) = font.find(l.c) {
                right = right.max(pen + g.offset.x + g.image.size().x);
            }
        }
        pen += advance_of(font, l.c);
    }
    right
}

/// Letters [from, to) of a line, without the space or newline that ended it.
#[derive(Clone, Copy)]
struct Line {
    from: usize,
    to: usize,
}

/// Breaks at newlines and, with `width` > 0 (at size 1), at the last space that keeps the line inside it.
fn break_lines(font: &FontData, letters: &[Letter], width: f32) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let finish = |lines: &mut Vec<Line>, start: usize, end: usize| {
        // Trailing spaces are not part of the line.
        let mut to = end;
        while to > start && letters[to - 1].c == ' ' {
            to -= 1;
        }
        lines.push(Line { from: start, to });
    };
    // The running width of the line, kept as the pen and the right edge, so a long text stays linear:
    // `measured` letters from `from` are in it (it starts again when a line does).
    let (mut pen, mut right, mut from, mut measured) = (0.0f32, 0.0f32, 0usize, 0usize);
    let mut i = 0usize;
    while i <= letters.len() {
        if i == letters.len() || letters[i].c == '\n' {
            finish(&mut lines, start, i);
            start = i + 1;
            i += 1;
            continue;
        }
        let too_wide = width > 0.0 && letters[i].c != ' ' && {
            if from != start || measured > i {
                (pen, right, from, measured) = (0.0, 0.0, start, start);
            }
            for l in &letters[measured..=i] {
                if l.c != ' ' {
                    if let Some(g) = font.find(l.c) {
                        right = right.max(pen + g.offset.x + g.image.size().x);
                    }
                }
                pen += advance_of(font, l.c);
            }
            measured = i + 1;
            right > width
        };
        if too_wide {
            // Back to the last space of this line; a single word too long breaks where it is.
            let mut space = i;
            while space > start && letters[space].c != ' ' {
                space -= 1;
            }
            if space > start {
                finish(&mut lines, start, space);
                start = space + 1;
                while start < letters.len() && letters[start].c == ' ' {
                    start += 1;
                }
                i = start;
                continue;
            }
            if i > start {
                finish(&mut lines, start, i);
                start = i;
                continue;
            }
        }
        i += 1;
    }
    lines
}

fn block_height(lines: usize, step: f32, cap_height: f32) -> f32 {
    if lines == 0 { 0.0 } else { (lines - 1) as f32 * step + cap_height }
}

fn place(letters: &[Letter], position: Vec2, style: &TextStyle, width: f32) -> Vec<Glyph> {
    let font = style.font.data();
    let scale = scale_of(style);
    let step = line_step(style, &font) * scale;
    let lines = break_lines(&font, letters, if width > 0.0 { width / scale } else { 0.0 });
    let time = time::real_total() as f32;
    let position = Vec2::new(position.x.floor(), position.y.floor());

    // Each letter's index in the text, counting every character except newlines.
    let mut index = vec![0i32; letters.len() + 1];
    let mut n = 0;
    for (i, l) in letters.iter().enumerate() {
        index[i] = n;
        if l.c != '\n' {
            n += 1;
        }
    }

    let mut glyphs = Vec::with_capacity(letters.len());
    for (l, line) in lines.iter().enumerate() {
        let w = line_width(&font, &letters[line.from..line.to]) * scale;
        let mut x = position.x;
        if width > 0.0 {
            match style.align {
                Align::Center => x += ((width - w) * 0.5).floor(),
                Align::Right => x += width - w,
                Align::Left => {}
            }
        } else {
            match style.align {
                Align::Center => x -= (w * 0.5).floor(),
                Align::Right => x -= w,
                Align::Left => {}
            }
        }
        let y = position.y + l as f32 * step;
        for i in line.from..line.to {
            let letter = letters[i];
            if letter.c != ' ' {
                if let Some(found) = font.find(letter.c) {
                    let mut glyph = Glyph {
                        character: letter.c,
                        image: found.image.clone(),
                        position: Vec2::new(x, y) + found.offset * scale,
                        scale,
                        color: letter.color,
                        index: index[i],
                        line: l as i32,
                    };
                    if letter.effects & WAVE != 0 {
                        glyph.position.y += ((time * 7.0 - glyph.index as f32 * 0.7).sin() * 1.5).round() * scale;
                    }
                    if letter.effects & SHAKE != 0 {
                        let k = glyph.index as u32;
                        glyph.position = glyph.position
                            + Vec2::new(noise_1d(time * 30.0, k * 2).round(), noise_1d(time * 30.0, k * 2 + 1).round()) * scale;
                    }
                    glyphs.push(glyph);
                }
            }
            x += advance_of(&font, letter.c) * scale;
        }
    }
    glyphs
}

fn queue(glyph: &Glyph, offset: Vec2, color: Color, style: &TextStyle) {
    sprite::draw(&Sprite2D {
        region: glyph.image.clone(),
        position: glyph.position + offset,
        scale: Vec2::splat(glyph.scale),
        origin: Some(Vec2::ZERO),
        color,
        layer: style.layer,
        depth: style.depth,
        ..Default::default()
    });
}

fn height_of(letters: &[Letter], style: &TextStyle, width: f32) -> f32 {
    let font = style.font.data();
    let scale = scale_of(style);
    let lines = if letters.is_empty() { 0 } else { break_lines(&font, letters, if width > 0.0 { width / scale } else { 0.0 }).len() };
    block_height(lines, line_step(style, &font) * scale, font.cap_height * scale)
}

// ---------------------------------------------------------------- Typewriter

/// Shows a text little by little, like a dialogue box. The text may carry rich markup.
///
///     line.start(&tr("intro.1"));
///     // update:
///     if line.update(time::delta()) > 0 { blip.play(); }
///     // draw:
///     text::draw_typewriter(&line, vec2(16.0, 200.0), &style, 288.0);
#[derive(Clone, Debug)]
pub struct Typewriter {
    /// Characters per second.
    pub speed: f32,
    /// Extra seconds after . ! ? … : and ; (half of it after a comma).
    pub pause: f32,
    source: String,
    plain: Vec<char>,
    shown: i32,
    wait: f32,
}

impl Default for Typewriter {
    fn default() -> Self {
        Self { speed: 40.0, pause: 0.25, source: String::new(), plain: Vec::new(), shown: 0, wait: 0.0 }
    }
}

impl Typewriter {
    pub fn start(&mut self, text: &str) {
        self.source = text.to_string();
        // Newlines are not counted, like Glyph::index.
        self.plain = strip(text).chars().filter(|&c| c != '\n').collect();
        self.shown = 0;
        self.wait = 0.0;
    }

    /// Advances by `seconds` (time::delta() each frame). Returns how many characters appeared.
    pub fn update(&mut self, seconds: f32) -> i32 {
        if self.done() {
            return 0;
        }
        let count = self.total();
        if self.speed <= 0.0 {
            let added = count - self.shown;
            self.skip();
            return added;
        }
        let before = self.shown;
        self.wait -= seconds;
        while self.wait <= 0.0 && self.shown < count {
            let c = self.plain[self.shown as usize];
            self.shown += 1;
            self.wait += 1.0 / self.speed;
            // A pause after punctuation that ends a phrase (not inside "..." or "3.14").
            let last = self.shown >= count || self.plain[self.shown as usize] == ' ';
            if last {
                if matches!(c, '.' | '!' | '?' | '…' | ':' | ';') {
                    self.wait += self.pause;
                } else if c == ',' {
                    self.wait += self.pause * 0.5;
                }
            }
        }
        self.shown - before
    }

    /// Shows everything at once.
    pub fn skip(&mut self) {
        self.shown = self.total();
        self.wait = 0.0;
    }
    pub fn done(&self) -> bool {
        self.shown >= self.total()
    }
    /// Characters shown so far, and in total (markup does not count).
    pub fn visible(&self) -> i32 {
        self.shown
    }
    pub fn total(&self) -> i32 {
        self.plain.len() as i32
    }
    pub fn text(&self) -> &str {
        &self.source
    }
}

// ---------------------------------------------------------------- functions

/// Width and height of the text (height: from the top of the capitals of the first line to the bottom of
/// the capitals of the last). With `width` > 0, wrapped to it first.
pub fn measure(text: &str, style: &TextStyle, width: f32) -> Vec2 {
    let letters = plain_letters(text, style.color);
    let font = style.font.data();
    let scale = scale_of(style);
    let lines = if letters.is_empty() { Vec::new() } else { break_lines(&font, &letters, if width > 0.0 { width / scale } else { 0.0 }) };
    let widest = lines.iter().map(|l| line_width(&font, &letters[l.from..l.to]) * scale).fold(0.0, f32::max);
    Vec2::new(widest, block_height(lines.len(), line_step(style, &font) * scale, font.cap_height * scale))
}

/// Splits the text into lines no wider than `width`, breaking at spaces (and inside a word that does not fit).
pub fn wrap(text: &str, width: f32, style: &TextStyle) -> Vec<String> {
    let letters = plain_letters(text, style.color);
    if letters.is_empty() {
        return Vec::new();
    }
    break_lines(&style.font.data(), &letters, width / scale_of(style))
        .iter()
        .map(|l| letters[l.from..l.to].iter().map(|k| k.c).collect())
        .collect()
}

/// The letters of the text, placed. With `width` > 0, wrapped to it and aligned inside [x, x + width].
pub fn layout(text: &str, position: Vec2, style: &TextStyle, width: f32) -> Vec<Glyph> {
    place(&plain_letters(text, style.color), position, style, width)
}

/// The same with rich markup (see rich). Waving and shaking letters move with time::real_total.
pub fn rich_layout(markup: &str, position: Vec2, style: &TextStyle, width: f32) -> Vec<Glyph> {
    place(&rich_letters(markup, style.color), position, style, width)
}

/// Draws laid-out letters (moved or recoloured by the game), with the style's shadow, outline and layer.
pub fn draw_glyphs(glyphs: &[Glyph], style: &TextStyle) {
    if style.shadow.a > 0.0 {
        for g in glyphs {
            queue(g, Vec2::splat(g.scale), style.shadow.with_alpha(style.shadow.a * g.color.a), style);
        }
    }
    if style.outline.a > 0.0 {
        for g in glyphs {
            let outline = style.outline.with_alpha(style.outline.a * g.color.a);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx != 0 || dy != 0 {
                        queue(g, Vec2::new(dx as f32, dy as f32) * g.scale, outline, style);
                    }
                }
            }
        }
    }
    for g in glyphs {
        queue(g, Vec2::ZERO, g.color, style);
    }
}

pub fn draw(text: &str, position: Vec2, style: &TextStyle) {
    draw_glyphs(&layout(text, position, style, 0.0), style);
}

/// The visible part of a Typewriter, laid out as the whole text so lines do not jump. Returns the height used.
pub fn draw_typewriter(typewriter: &Typewriter, position: Vec2, style: &TextStyle, width: f32) -> f32 {
    let letters = rich_letters(typewriter.text(), style.color);
    let mut glyphs = place(&letters, position, style, width);
    glyphs.retain(|g| g.index < typewriter.visible());
    draw_glyphs(&glyphs, style);
    height_of(&letters, style, width)
}

/// Wrapped to `width`. Returns the height used.
pub fn paragraph(text: &str, position: Vec2, width: f32, style: &TextStyle) -> f32 {
    let letters = plain_letters(text, style.color);
    draw_glyphs(&place(&letters, position, style, width), style);
    height_of(&letters, style, width)
}

/// Text with markup in square brackets, closed by [/] (the last one opened):
/// colours by name ([red], [gold], [sky blue] or [skyblue]: any of colors) or [#ff8800];
/// [wave] letters that float up and down, [shake] letters that tremble; [[ writes a '['.
/// Unknown tags are written as they are. With `width` > 0 it wraps. Returns the height used.
pub fn rich(markup: &str, position: Vec2, style: &TextStyle, width: f32) -> f32 {
    let letters = rich_letters(markup, style.color);
    draw_glyphs(&place(&letters, position, style, width), style);
    height_of(&letters, style, width)
}

/// The text without its markup.
pub fn strip(markup: &str) -> String {
    rich_letters(markup, colors::WHITE).iter().map(|l| l.c).collect()
}
