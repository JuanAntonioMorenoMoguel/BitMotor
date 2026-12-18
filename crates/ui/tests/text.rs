//! Ported from tests/Text/TextTests.cpp and LanguageTests.cpp.
use bitmotor_core::colors::{self, Color};
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::sprite::detail as sprites;
use bitmotor_core::render::{Atlas, Filter, Layer, Texture};
use bitmotor_core::{events, settings};
use bitmotor_ui::text::{self, detail, Align, AtlasFontLayout, Font, Glyph, LanguageChanged, TextStyle, TtfOptions, Typewriter};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn style() -> TextStyle {
    TextStyle::default()
}

fn blank() -> Texture {
    Texture::from_pixels(32, 32, vec![255; 32 * 32 * 4], Filter::Nearest)
}

fn first_x(glyphs: &[Glyph]) -> f32 {
    glyphs.first().map_or(-1.0, |g| g.position.x)
}

fn join(lines: &[String]) -> String {
    lines.join("|")
}

fn measure(text: &str) -> Vec2 {
    text::measure(text, &style(), 0.0)
}

#[test]
fn pixel_font_has_every_printable_character() {
    let font = Font::pixel();
    assert!(font.is_some());
    for c in (33u8..127).map(char::from) {
        assert!(font.has(c), "{c}");
    }
    for c in "áéíóúüñÁÉÍÓÚÜÑ¿¡çÇàèòâêô€…ºª°".chars() {
        assert!(font.has(c), "{c}");
    }
    assert!(font.has('—'));
    assert!(!font.has('漢'));
    assert_eq!(font.cap_height(), 7.0);
    assert_eq!(font.line_height(), 11.0);
}

#[test]
fn atlas_font_falls_back_to_capitals() {
    let atlas = Atlas::parse(
        r#"{"sprites": {"f_65": [0, 0, 5, 9, 0, 0], "f_66": [6, 0, 5, 9, 0, 0], "tree": [0, 10, 8, 8, 0, 0], "f_x": [0, 0, 1, 1, 0, 0]}}"#,
        blank(),
        "test",
    );
    let font = Font::from_atlas(&atlas, &AtlasFontLayout::default());
    assert!(font.is_some());
    assert!(font.has('A'));
    assert!(font.has('a'));
    assert!(font.has('á'));
    assert!(font.has('Á'));
    assert!(!font.has('C'));
    let glyphs = text::layout("ab", Vec2::ZERO, &TextStyle { font: font.clone(), ..style() }, 0.0);
    assert_eq!(glyphs.len(), 2);
    assert_eq!(glyphs[1].image.area, Rect::new(6.0, 0.0, 5.0, 9.0));
    let none = Atlas::parse(r#"{"sprites": {"tree": [0, 0, 8, 8, 0, 0]}}"#, blank(), "test");
    assert!(!Font::from_atlas(&none, &AtlasFontLayout::default()).is_some());
}

#[test]
fn default_font_replaces_the_pixel_one() {
    let atlas = Atlas::parse(r#"{"sprites": {"f_65": [0, 0, 9, 9, 0, 0]}}"#, blank(), "test");
    let big = Font::from_atlas(&atlas, &AtlasFontLayout { advance: 10.0, ..Default::default() });
    assert_eq!(Font::default_font(), Font::pixel());
    Font::set_default(&big);
    assert_eq!(Font::default_font(), big);
    assert_eq!(measure("AA").x, 19.0);
    assert!(!Font::default().has('B'));
    Font::set_default(&Font::default());
    assert_eq!(Font::default_font(), Font::pixel());
    assert_eq!(measure("AA").x, 11.0);
}

#[test]
fn text_utf8_round_trips() {
    let s = "Año ¿qué? 漢 🎮";
    assert_eq!(detail::encode(&detail::decode(s)), s);
}

#[test]
fn text_measure_counts_the_capitals() {
    assert_eq!(measure(""), v(0.0, 0.0));
    assert_eq!(measure("A"), v(5.0, 7.0));
    assert_eq!(measure("AB"), v(11.0, 7.0));
    assert_eq!(measure("AB "), v(11.0, 7.0));
    assert_eq!(measure("A\nBCD"), v(17.0, 18.0));
    assert_eq!(text::measure("AB", &TextStyle { size: 3, ..style() }, 0.0), v(33.0, 21.0));
    assert_eq!(text::measure("A\nB", &TextStyle { line_height: 9.0, ..style() }, 0.0), v(5.0, 16.0));
}

#[test]
fn text_scale_rounds_to_whole_pixels() {
    settings::edit(|s| s.text_scale = 1.5);
    assert_eq!(measure("A"), v(10.0, 14.0));
    assert_eq!(text::measure("A", &TextStyle { size: 3, ..style() }, 0.0), v(25.0, 35.0));
    settings::edit(|s| s.text_scale = 0.5);
    assert_eq!(measure("A"), v(5.0, 7.0));
    settings::edit(|s| s.text_scale = 1.0);
}

#[test]
fn text_wrap_breaks_at_spaces() {
    let s = style();
    assert_eq!(join(&text::wrap("hello world and more", 65.0, &s)), "hello world|and more");
    assert_eq!(join(&text::wrap("hello world and more", 64.0, &s)), "hello|world and|more");
    assert_eq!(join(&text::wrap("abcdefghij", 29.0, &s)), "abcde|fghij");
    assert_eq!(join(&text::wrap("one\n\ntwo", 100.0, &s)), "one||two");
    assert_eq!(join(&text::wrap("a   b", 5.0, &s)), "a|b");
    assert_eq!(join(&text::wrap("hello world", 130.0, &TextStyle { size: 2, ..style() })), "hello world");
    assert_eq!(text::measure("hello world and more", &s, 65.0), v(65.0, 18.0));
}

#[test]
fn text_layout_places_and_aligns() {
    let glyphs = text::layout("A B\nC", v(10.7, 20.0), &style(), 0.0);
    assert_eq!(glyphs.len(), 3);
    assert_eq!(glyphs[0].position, v(10.0, 18.0));
    assert_eq!(glyphs[1].position, v(22.0, 18.0));
    assert_eq!(glyphs[2].position, v(10.0, 29.0));
    assert_eq!((glyphs[0].index, glyphs[1].index, glyphs[2].index), (0, 2, 3));
    assert_eq!(glyphs[2].line, 1);
    let at = |align, width| first_x(&text::layout("AB", if width > 0.0 { v(0.0, 0.0) } else { v(100.0, 0.0) }, &TextStyle { align, ..style() }, width));
    assert_eq!(at(Align::Center, 0.0), 95.0);
    assert_eq!(at(Align::Right, 0.0), 89.0);
    assert_eq!(at(Align::Center, 31.0), 10.0);
    assert_eq!(at(Align::Right, 31.0), 20.0);
    let big = text::layout("AB", Vec2::ZERO, &TextStyle { size: 2, ..style() }, 0.0);
    assert_eq!(big[1].position, v(12.0, -4.0));
    assert_eq!(big[1].scale, 2.0);
}

#[test]
fn text_rich_markup() {
    assert_eq!(text::strip("[red]a[/]b[[c[unknown]d[wave]e[/]"), "ab[c[unknown]de");
    assert_eq!(text::strip("[#FF8800]x[/][sky blue]y[/][Dark_Red]z[/]"), "xyz");
    assert_eq!(text::strip("[#GG0000]x"), "[#GG0000]x");
    assert_eq!(text::strip("[/]a"), "a");
    let half = TextStyle { color: colors::WHITE.with_alpha(0.5), ..style() };
    let glyphs = text::rich_layout("[red]A[gold]B[/]C[/]D", Vec2::ZERO, &half, 0.0);
    assert_eq!(glyphs.len(), 4);
    assert_eq!(glyphs[0].color, colors::RED.with_alpha(0.5));
    assert_eq!(glyphs[1].color, colors::GOLD.with_alpha(0.5));
    assert_eq!(glyphs[2].color, colors::RED.with_alpha(0.5));
    assert_eq!(glyphs[3].color, colors::WHITE.with_alpha(0.5));
    assert_eq!(glyphs[3].index, 3);
    assert_eq!(text::rich_layout("[#00FF00]A", Vec2::ZERO, &style(), 0.0)[0].color.to_hex(), Color::hex(0x00FF00).to_hex());
    for g in text::rich_layout("[wave][shake]ABCD", Vec2::ZERO, &style(), 0.0) {
        assert_eq!(g.position.x, g.position.x.round());
        assert_eq!(g.position.y, g.position.y.round());
    }
}

#[test]
fn text_draw_queues_shadow_and_outline() {
    sprites::reset();
    text::draw("AB", Vec2::ZERO, &style());
    let q = sprites::queued();
    assert_eq!(q.len(), 2);
    assert_eq!(q[0].layer, Layer::Hud);
    sprites::reset();
    text::draw("AB", Vec2::ZERO, &TextStyle { shadow: colors::BLACK, ..style() });
    let q = sprites::queued();
    assert_eq!(q.len(), 4);
    assert_eq!(q[0].x, 1.0);
    sprites::reset();
    text::draw("AB", Vec2::ZERO, &TextStyle { outline: colors::BLACK, layer: Layer::World, depth: 5.0, ..style() });
    let q = sprites::queued();
    assert_eq!(q.len(), 18);
    assert_eq!(q.last().unwrap().layer, Layer::World);
    assert_eq!(q.last().unwrap().depth, 5.0);
    sprites::reset();
    assert_eq!(text::paragraph("hello world and more", Vec2::ZERO, 65.0, &style()), 18.0);
    assert_eq!(text::rich("[red]hi[/]", Vec2::ZERO, &style(), 0.0), 7.0);
    sprites::reset();
}

#[test]
fn typewriter_shows_letters_over_time() {
    let mut line = Typewriter::default();
    line.speed = 10.0;
    line.pause = 0.5;
    line.start("[red]Hi.[/] Yo");
    assert_eq!(line.total(), 6);
    assert_eq!(line.visible(), 0);
    assert_eq!(line.update(0.25), 3);
    assert_eq!(line.visible(), 3);
    assert_eq!(line.update(0.5), 0);
    assert_eq!(line.update(0.2), 2);
    assert!(!line.done());
    line.skip();
    assert!(line.done());
    assert_eq!(line.visible(), 6);
    assert_eq!(line.update(1.0), 0);

    line.start("AB CD");
    line.update(0.15);
    sprites::reset();
    assert_eq!(text::draw_typewriter(&line, Vec2::ZERO, &style(), 0.0), 7.0);
    assert_eq!(sprites::queued().len(), 2);
    sprites::reset();
    line.speed = 0.0;
    line.start("ABC");
    assert_eq!(line.update(0.01), 3);
}

#[test]
fn translator_changes_the_plain_text() {
    text::set_translator(Some(Box::new(|t: &str| if t == "Hola" { "Hello there".to_string() } else { t.to_string() })));
    assert_eq!(measure("Hola").x, measure("Hello there").x);
    assert_eq!(text::wrap("Hola", 1000.0, &style()), vec!["Hello there".to_string()]);
    assert_eq!(text::layout("Hola", Vec2::ZERO, &style(), 0.0).len(), text::layout("Hello there", Vec2::ZERO, &style(), 0.0).len());
    text::set_translator(None);
    assert!(measure("Hola").x < measure("Hello there").x);
}

fn test_font() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../bitmotor/examples/13_Extras/Assets/fonts/PressStart2P.ttf")
}

#[test]
fn true_type_fonts_are_rasterised() {
    let bytes = std::fs::read(test_font()).expect("the test font");
    let baked = detail::bake_ttf(&bytes, &TtfOptions { size: 8.0, smooth: false, ..Default::default() }).expect("bake");
    assert_eq!(baked.width, 512);
    assert!(baked.height > 0);
    assert_eq!(baked.cap_height, 7.0);
    assert_eq!(baked.space, 8.0);
    let find = |c: char| baked.glyphs.iter().find(|g| g.character == c);
    let h = find('H').expect("H");
    assert_eq!(h.advance, 8.0);
    assert_eq!(h.offset.y, 0.0);
    assert_eq!(h.area.height, 7.0);
    assert!(baked.pixels.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
    assert!(find('ñ').is_some());
    assert!(find('漢').is_none());
    let soft = detail::bake_ttf(&bytes, &TtfOptions { size: 13.0, ..Default::default() }).expect("bake");
    assert!(soft.pixels.chunks_exact(4).any(|p| p[3] > 0 && p[3] < 255));
    let mut junk = [0u8; 64];
    junk[..3].copy_from_slice(&[1, 2, 3]);
    let error = detail::bake_ttf(&junk, &TtfOptions::default()).unwrap_err();
    assert!(!error.is_empty());
}

#[test]
fn true_type_fonts_draw_text() {
    let font = Font::load(test_font(), &TtfOptions { size: 8.0, smooth: false, ..Default::default() });
    assert!(font.is_some());
    assert_eq!(font.cap_height(), 7.0);
    assert!(font.has('A'));
    assert!(font.has('é'));
    let with = TextStyle { font: font.clone(), ..style() };
    let size = text::measure("HH", &with, 0.0);
    assert_eq!(size.y, 7.0);
    assert!(size.x > 8.0 && size.x <= 16.0);
    let glyphs = text::layout("AB", v(10.0, 20.0), &with, 0.0);
    assert_eq!(glyphs.len(), 2);
    assert_eq!(glyphs[1].position.x - glyphs[0].position.x, 8.0);
    assert!(!Font::load("missing.ttf", &TtfOptions::default()).is_some());
}

// ---------------------------------------------------------------- languages

/// A lang/ folder with English and Spanish, used for the language until it is dropped.
struct Languages {
    folder: PathBuf,
}

impl Languages {
    fn new(name: &str) -> Languages {
        let folder = std::env::temp_dir().join("BitMotorRustTests").join(name).join("lang");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("en.json"),
            r#"{"language": "English", "menu": {"play": "Play", "quit": "Quit"}, "score": "Score: {0}", "pair": "{1} and {0}", "only.english": "Hi", "level": 3}"#,
        )
        .unwrap();
        std::fs::write(folder.join("es.json"), r#"{"language": "Español", "menu": {"play": "Jugar"}, "score": "Puntos: {0}", "pair": "{1} y {0}"}"#).unwrap();
        std::fs::write(folder.join("broken.json"), "{ nope").unwrap();
        detail::set_language_folder(Some(folder.clone()));
        settings::edit(|s| s.language.clear());
        Languages { folder }
    }
}

impl Drop for Languages {
    fn drop(&mut self) {
        detail::set_language_folder(None);
        settings::edit(|s| s.language.clear());
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn language_translates_with_fallbacks() {
    let _languages = Languages::new("translate");
    text::set_language("es");
    assert_eq!(text::language(), "es");
    assert_eq!(settings::get().language, "es");
    assert_eq!(text::tr("menu.play"), "Jugar");
    assert_eq!(text::tr("menu.quit"), "Quit");
    assert_eq!(text::tr("menu.nothing"), "menu.nothing");
    assert_eq!(text::tr_with("score", &[&12]), "Puntos: 12");
    assert_eq!(text::tr_with("pair", &[&"a", &String::from("b")]), "b y a");
    assert_eq!(text::tr("level"), "3");
    text::set_language("en");
    assert_eq!(text::tr("menu.play"), "Play");
}

#[test]
fn language_finds_files_and_names() {
    let _languages = Languages::new("files");
    let codes = text::languages();
    assert_eq!(codes.len(), 3);
    assert_eq!(codes[1], "en");
    assert_eq!(text::language_name("es"), "Español");
    assert_eq!(text::language_name("xx"), "xx");
    text::set_language("es-MX");
    assert_eq!(text::language(), "es");
    text::set_language("xx");
    assert_eq!(text::language(), "en");
    text::set_language("broken");
    assert_eq!(text::tr("menu.play"), "Play");
}

#[test]
fn language_changes_are_announced() {
    let _languages = Languages::new("announced");
    text::set_language("en");
    let heard = Rc::new(RefCell::new(String::new()));
    let h = heard.clone();
    let _listen = events::on::<LanguageChanged>(move |e| *h.borrow_mut() = e.language.clone());
    text::set_language("es");
    assert_eq!(*heard.borrow(), "es");
    heard.borrow_mut().clear();
    text::set_language("es");
    assert_eq!(*heard.borrow(), "");
    settings::edit(|s| s.language = "en".into());
    settings::apply();
    assert_eq!(*heard.borrow(), "en");
    assert_eq!(text::tr("menu.play"), "Play");
}

#[test]
fn numbers_follow_the_language() {
    let _languages = Languages::new("numbers");
    text::set_language("en");
    assert_eq!(text::number(0.0, 0), "0");
    assert_eq!(text::number(999.0, 0), "999");
    assert_eq!(text::number(12500.0, 0), "12,500");
    assert_eq!(text::number(-1234567.0, 0), "-1,234,567");
    assert_eq!(text::number(1234.5, 2), "1,234.50");
    assert_eq!(text::number(-0.001, 0), "0");
    assert_eq!(text::short_number(950.0), "950");
    assert_eq!(text::short_number(1000.0), "1K");
    assert_eq!(text::short_number(12500.0), "12.5K");
    assert_eq!(text::short_number(999960.0), "1M");
    assert_eq!(text::short_number(3400000.0), "3.4M");
    assert_eq!(text::short_number(-2500000000.0), "-2.5B");
    assert_eq!(text::short_number(250000.0), "250K");
    assert_eq!(text::percent(0.42, 0), "42%");
    assert_eq!(text::percent(0.1234, 1), "12.3%");
    text::set_language("es");
    assert_eq!(text::number(12500.0, 0), "12.500");
    assert_eq!(text::number(1234.5, 2), "1.234,50");
    assert_eq!(text::short_number(12500.0), "12,5K");
}

#[test]
fn clock_formats_seconds() {
    assert_eq!(text::clock(0.0, false), "0:00");
    assert_eq!(text::clock(65.0, false), "1:05");
    assert_eq!(text::clock(65.9, false), "1:05");
    assert_eq!(text::clock(3725.0, false), "1:02:05");
    assert_eq!(text::clock(65.32, true), "1:05.32");
    assert_eq!(text::clock(59.999, true), "0:59.99");
    assert_eq!(text::clock(-5.0, false), "-0:05");
}
