//! Port of tests/Colors/ColorTests.cpp.
use bitmotor_core::colors::{self, Color};
use bitmotor_core::log;
use bitmotor_core::math::lerp;

#[test]
fn color_from_hex_and_bytes() {
    const ORANGE: Color = Color::hex(0xFF8000);
    assert!(ORANGE.r == 1.0 && ORANGE.b == 0.0 && ORANGE.a == 1.0);
    assert!((ORANGE.g - 128.0 / 255.0).abs() < 1e-6);
    assert_eq!(Color::bytes(255, 128, 0, 255), ORANGE);
    assert_eq!(Color::hex_text("#FF8000"), ORANGE);
    assert_eq!(Color::hex_text("ff8000"), ORANGE);
    assert_eq!(Color::hex_text("#FF800080"), Color::bytes(255, 128, 0, 128));
    assert_eq!(ORANGE.to_hex(), "#FF8000FF");
}

#[test]
fn color_invalid_text_is_magenta_and_warns() {
    let before = log::problems();
    assert_eq!(Color::hex_text("#12345"), colors::MAGENTA);
    assert_eq!(Color::hex_text("#GG0000"), colors::MAGENTA);
    assert_eq!(log::problems(), before + 2);
    assert_eq!(Color::parse("#12345"), None);
}

#[test]
fn color_operations() {
    assert_eq!(colors::RED.with_alpha(0.5), Color::new(1.0, 0.0, 0.0, 0.5));
    assert_eq!(colors::BLACK.lighter(0.5), Color::rgb(0.5, 0.5, 0.5));
    assert_eq!(colors::WHITE.darker(0.25), Color::rgb(0.75, 0.75, 0.75));
    assert_eq!(colors::BLACK.lerp(colors::WHITE.with_alpha(0.0), 0.5), Color::new(0.5, 0.5, 0.5, 0.5));
    assert_eq!(lerp(colors::BLACK, colors::WHITE, 1.0), colors::WHITE);
    assert_eq!(colors::TRANSPARENT.a, 0.0);
    assert_eq!(colors::PHOSPHOR.to_hex(), "#33FF66FF");
}

#[test]
fn color_json_round_trip() {
    let text = serde_json::to_string(&colors::PHOSPHOR).unwrap();
    assert_eq!(text, "\"#33FF66FF\"");
    let back: Color = serde_json::from_str(&text).unwrap();
    assert_eq!(back, colors::PHOSPHOR);
    let list: Color = serde_json::from_str("[1, 0, 0]").unwrap();
    assert_eq!(list, colors::RED);
}
