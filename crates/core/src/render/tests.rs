//! Render tests (ported from tests/Render): they reach the queues inside the crate, like the C++ Detail:: calls.
use super::atlas::*;
use super::camera::*;
use super::light::{self, lighting, Light2D, ScreenEffects};
use super::particles::*;
use super::sprite::{self, Layer, QueuedSprite, RenderTexture, Sprite2D, SpriteBatch, SpriteInstance, STATE};
use super::sprite_file::*;
use super::texture::*;
use crate::colors::{self, Color};
use crate::math::{vec2, Rect, Vec2, PI, TAU};
use std::collections::BTreeMap;

fn queue() -> Vec<QueuedSprite> {
    STATE.with(|s| s.borrow().queue.clone())
}
fn targets_len() -> usize {
    STATE.with(|s| s.borrow().targets.len())
}
fn near(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-3
}
fn solid(size: u32) -> Texture {
    Texture::from_pixels(size, size, vec![200; (size * size * 4) as usize], Filter::Nearest)
}
fn step(p: &mut Particles, updates: i32) {
    for _ in 0..updates {
        crate::time::begin_update();
        p.update();
    }
}

// ---------------------------------------------------------------- sprite files

fn small() -> SpriteFile {
    let color = |name: &str, c: Color, emit: f32| SpriteColor { name: name.into(), color: c, emit };
    let mut s = SpriteFile {
        size: [4, 4],
        pivot: vec2(2.0, 4.0),
        palette: vec![
            color("clear", Color::new(0.0, 0.0, 0.0, 0.0), 0.0),
            color("red", Color::new(1.0, 0.0, 0.0, 1.0), 0.0),
            color("steel", Color::new(0.4, 0.4, 0.4, 1.0), 0.0),
            color("lamp", Color::new(0.0, 1.0, 0.0, 1.0), 1.0),
        ],
        layers: vec![SpriteLayer { name: "art".into(), ..Default::default() }],
        frames: vec![SpriteFrame { duration: 100 }, SpriteFrame { duration: 100 }, SpriteFrame { duration: 200 }],
        ..Default::default()
    };
    let mut a = SpriteCel::default();
    a.set_indices([1, 1], [2, 1], &[1, 1]);
    s.cels.push(a);
    s.cels.push(SpriteCel { frame: 1, link: 0, ..Default::default() });
    s
}

fn pixel(f: &BakedFrame, x: i32, y: i32, normals: bool) -> [u8; 4] {
    let b = if normals { &f.normals } else { &f.color };
    let i = ((y * f.width + x) * 4) as usize;
    [b[i], b[i + 1], b[i + 2], b[i + 3]]
}

fn layer(name: &str, kind: &str) -> SpriteLayer {
    SpriteLayer { name: name.into(), kind: kind.into(), ..Default::default() }
}

fn tag(name: &str, from: i32, to: i32, direction: &str, looping: bool, events: &[(&str, &[i32])]) -> SpriteTag {
    SpriteTag {
        name: name.into(),
        from,
        to,
        direction: direction.into(),
        looping,
        events: events.iter().map(|(k, v)| (k.to_string(), v.to_vec())).collect(),
    }
}

fn socket(name: &str, frame: &str, at: &[f32]) -> SpriteSocket {
    SpriteSocket { name: name.into(), frames: BTreeMap::from([(frame.to_string(), at.to_vec())]) }
}

#[test]
fn sprite_file_round_trips_exactly() {
    let mut s = small();
    s.tags = vec![tag("idle", 0, 2, "pingpong", true, &[("blink", &[1])])];
    s.sockets = vec![socket("hand", "0", &[3.0, 2.0, 90.0])];
    let first = s.to_json();
    let back = SpriteFile::parse(&first, "test").unwrap();
    assert_eq!(back.to_json(), first);
    assert_eq!(back, s);
    assert_eq!(back.cels[0].indices().len(), 2);
    assert!(SpriteFile::parse(&SpriteFile::default().to_json(), "sprite").is_some());
    let minimal = SpriteFile::parse(r#"{"Format": "bitsprite"}"#, "sprite").unwrap();
    assert_eq!(minimal.size[0], 16);
}

#[test]
fn sprite_file_rejects_other_files() {
    assert!(SpriteFile::parse(r#"{"Format": "bitmusic"}"#, "s").is_none());
    assert!(SpriteFile::parse(r#"{"Format": "bitsprite", "Size": [0, 4]}"#, "s").is_none());
    assert!(SpriteFile::parse("{ not json", "s").is_none());
    assert!(SpriteFile::parse(r#"{"Format": "bitsprite", "Version": 1e309}"#, "s").is_none());
}

#[test]
fn sprite_cel_indices_survive_base64() {
    for n in 0..7 {
        let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 250) as u8).collect();
        let mut cel = SpriteCel::default();
        cel.set_indices([0, 0], [n, 1], &bytes);
        assert_eq!(cel.indices(), bytes);
    }
    let broken = SpriteCel { size: [2, 1], pixels: "@@@@".into(), ..Default::default() };
    assert!(broken.indices().is_empty());
}

#[test]
fn sprite_bakes_pixels_and_links() {
    let s = small();
    let f = s.bake(0);
    assert_eq!(f.width, 4);
    assert_eq!(f.color.len(), 64);
    assert_eq!(pixel(&f, 1, 1, false), [255, 0, 0, 255]);
    assert_eq!(pixel(&f, 2, 1, false), [255, 0, 0, 255]);
    assert_eq!(pixel(&f, 0, 0, false)[3], 0);
    assert_eq!(pixel(&f, 1, 1, true), [128, 128, 255, 0]);
    assert_eq!(s.bake(1).color, f.color);
    assert_eq!(pixel(&s.bake(2), 1, 1, false)[3], 0);
    assert_eq!(s.bake(9).color.len(), 64);
}

#[test]
fn sprite_skips_hidden_layers() {
    let mut s = small();
    s.layers[0].visible = false;
    assert_eq!(pixel(&s.bake(0), 1, 1, false)[3], 0);
    s.layers[0].visible = true;
    s.layers[0].reference = true;
    assert_eq!(pixel(&s.bake(0), 1, 1, false)[3], 0);
    s.layers[0].reference = false;
    s.layers.insert(0, layer("folder", "group"));
    s.layers[0].visible = false;
    s.layers[1].parent = 0;
    for cel in &mut s.cels {
        cel.layer = 1;
    }
    assert_eq!(pixel(&s.bake(0), 1, 1, false)[3], 0);
    s.layers[0].visible = true;
    assert_eq!(pixel(&s.bake(0), 1, 1, false)[3], 255);
}

#[test]
fn sprite_bakes_pieces() {
    let mut s = small();
    s.size = [12, 12];
    s.layers = vec![layer("body", "pieces")];
    let mut cel = SpriteCel::default();
    cel.pieces.push(SpritePiece {
        shape: "box".into(),
        at: vec2(6.0, 6.0),
        size: vec2(8.0, 8.0),
        material: "steel".into(),
        height: 3.0,
        bevel: 2.0,
        ..Default::default()
    });
    cel.pieces.push(SpritePiece {
        shape: "pixel".into(),
        at: vec2(6.0, 6.0),
        material: "lamp".into(),
        height: 3.0,
        z: 1,
        ..Default::default()
    });
    s.cels = vec![cel];
    let f = s.bake(0);
    assert_eq!(pixel(&f, 1, 5, false)[3], 0);
    assert_eq!(pixel(&f, 2, 5, false)[3], 255);
    assert_eq!(pixel(&f, 9, 5, false)[3], 255);
    assert_eq!(pixel(&f, 10, 5, false)[3], 0);
    assert_eq!(pixel(&f, 5, 5, false), [102, 102, 102, 255]);
    assert!(pixel(&f, 2, 5, false)[0] > 102);
    assert!(pixel(&f, 9, 5, false)[0] < 102);
    assert!(pixel(&f, 2, 5, true)[0] < 128);
    assert!(pixel(&f, 5, 9, true)[1] > 128);
    assert_eq!(pixel(&f, 6, 6, false)[1], 255);
    assert_eq!(pixel(&f, 6, 6, true)[3], 255);
    s.cels[0].pieces.push(SpritePiece {
        shape: "paint".into(),
        at: vec2(0.0, 0.0),
        to: vec2(2.0, 2.0),
        material: "red".into(),
        z: 2,
        ..Default::default()
    });
    let f = s.bake(0);
    assert_eq!(pixel(&f, 2, 2, false)[0], 255);
    assert_eq!(pixel(&f, 1, 1, false)[3], 0);
}

#[test]
fn sprite_bakes_other_shapes() {
    let mut s = small();
    s.size = [16, 16];
    s.layers = vec![layer("body", "pieces")];
    let piece = |shape: &str, at: Vec2, size: Vec2| SpritePiece {
        shape: shape.into(),
        at,
        size,
        material: "steel".into(),
        ..Default::default()
    };
    let mut cel = SpriteCel::default();
    cel.pieces.push(piece("ellipsoid", vec2(4.0, 4.0), vec2(6.0, 6.0)));
    cel.pieces.push(piece("capsule", vec2(12.0, 4.0), vec2(4.0, 8.0)));
    let mut line = piece("line", vec2(0.0, 15.0), vec2(1.0, 1.0));
    line.to = vec2(15.0, 12.0);
    cel.pieces.push(line);
    let mut poly = piece("polygon", vec2(0.0, 0.0), vec2(1.0, 1.0));
    poly.points = vec![vec2(1.0, 8.0), vec2(7.0, 8.0), vec2(4.0, 12.0)];
    cel.pieces.push(poly);
    s.cels = vec![cel];
    let f = s.bake(0);
    assert_eq!(pixel(&f, 4, 4, false)[3], 255);
    assert_eq!(pixel(&f, 1, 1, false)[3], 0);
    assert_eq!(pixel(&f, 12, 1, false)[3], 255);
    assert_eq!(pixel(&f, 0, 15, false)[3], 255);
    assert_eq!(pixel(&f, 15, 12, false)[3], 255);
    for x in 0..16 {
        assert!((11..16).any(|y| pixel(&f, x, y, false)[3] == 255));
    }
    assert_eq!(pixel(&f, 4, 9, false)[3], 255);
    assert_eq!(pixel(&f, 1, 11, false)[3], 0);
}

#[test]
fn sprite_draws_outline() {
    let mut s = small();
    s.outline = "auto".into();
    let f = s.bake(0);
    assert_eq!(pixel(&f, 1, 0, false), [89, 0, 0, 255]);
    assert_eq!(pixel(&f, 0, 1, false)[3], 255);
    assert_eq!(pixel(&f, 0, 0, false)[3], 0);
    s.outline = "steel".into();
    assert_eq!(pixel(&s.bake(0), 3, 1, false), [102, 102, 102, 255]);
}

#[test]
fn sprites_pack_into_an_atlas() {
    let mut hero = small();
    hero.tags = vec![tag("walk", 0, 2, "pingpong", true, &[("step", &[0, 2])])];
    hero.sockets = vec![socket("hand", "0", &[3.0, 2.0, 90.0])];
    let mut coin = small();
    coin.frames = vec![SpriteFrame { duration: 100 }];
    let a = pack_sprites(&[("hero".into(), hero.clone()), ("coin".into(), coin.clone())], 1);
    let b = pack_sprites(&[("coin".into(), coin), ("hero".into(), hero)], 1);
    assert_eq!(a.json, b.json);
    assert_eq!(a.image.color, b.image.color);
    let json: serde_json::Value = serde_json::from_str(&a.json).unwrap();
    assert_eq!(json["filter"], "nearest");
    let sprites = json["sprites"].as_object().unwrap();
    assert!(sprites.contains_key("coin"));
    assert_eq!(sprites.len(), 5);
    assert!(sprites.contains_key("hero_walk_3"));
    let walk = &json["animations"]["hero_walk"];
    assert_eq!(walk["fps"].as_f64(), Some(10.0));
    assert_eq!(walk["durations"], serde_json::json!([1, 1, 2, 1]));
    assert_eq!(walk["events"]["step"], serde_json::json!([0, 2]));
    assert_eq!(sprites["coin"][0], sprites["hero_walk_1"][0]);
    assert_eq!(sprites["coin"][1], sprites["hero_walk_1"][1]);
    assert_eq!(a.image.width, 8);
    assert_eq!(a.image.height, 9);
    assert_eq!(sprites["coin"][4].as_f64(), Some(2.0));
    assert_eq!(json["sockets"]["hero_walk_0"]["hand"], serde_json::json!([1.0, -2.0, 90.0]));
    assert!(json["sockets"].get("hero_walk_1").is_none());
    // The same text as the C++ writer: sorted keys, tabs, a final newline.
    assert!(a.json.starts_with("{\n\t\"animations\": {"));
    assert!(a.json.ends_with("}\n"));
}

// ---------------------------------------------------------------- atlas

fn blank() -> Texture {
    Texture::from_pixels(64, 64, vec![255; 64 * 64 * 4], Filter::Nearest)
}

const ATLAS: &str = r#"{
  "filter": "nearest",
  "sprites": {
    "coin": [0, 0, 8, 8, 4, 4],
    "walk_2": [32, 0, 16, 16, 8, 16],
    "walk_0": [0, 16, 16, 16, 8, 16],
    "walk_1": [16, 16, 16, 16, 8, 16],
    "walk_10": [48, 48, 16, 16, 8, 16],
    "big": [0, 32, 32, 32, 16, 32, 2],
    "open_0": [0, 0, 4, 4, 0, 0],
    "open_1": [4, 0, 4, 4, 0, 0]
  },
  "animations": {
    "walk": {"fps": 10, "durations": [1, 2, 1], "events": {"step": [0, 2]}},
    "open": {"fps": 4, "loop": false}
  },
  "sockets": {"walk_1": {"hand": [6, -10, 90]}, "big": {"tip": [8, 0]}}
}"#;

#[test]
fn atlas_reads_sprites() {
    let atlas = Atlas::parse(ATLAS, blank(), "test");
    assert!(atlas.is_some());
    assert!(atlas.has("coin"));
    assert!(!atlas.has("nope"));
    let coin = atlas.sprite("coin");
    assert!(coin.is_some());
    assert_eq!(coin.area, Rect::new(0.0, 0.0, 8.0, 8.0));
    assert_eq!(coin.pivot, vec2(4.0, 4.0));
    assert_eq!(coin.size(), vec2(8.0, 8.0));
    assert_eq!(atlas.sprite("big").size(), vec2(16.0, 16.0));
    assert!(!atlas.sprite("nope").is_some());
    assert_eq!(atlas.names().len(), 8);
}

#[test]
fn atlas_rejects_broken_json() {
    assert!(!Atlas::parse("{ not json", blank(), "t").is_some());
    assert!(!Atlas::parse(r#"{"frames": {}}"#, blank(), "t").is_some());
    assert!(!Atlas::default().sprite("coin").is_some());
}

#[test]
fn animation_gathers_numbered_frames() {
    let atlas = Atlas::parse(ATLAS, blank(), "test");
    let walk = atlas.animation("walk");
    assert_eq!(walk.count(), 3);
    assert_eq!(walk.fps(), 10.0);
    assert!(walk.loops());
    assert_eq!(walk.frame(0.0).area, Rect::new(0.0, 16.0, 16.0, 16.0));
    assert_eq!(atlas.animation("coin").count(), 1);
    assert!(!atlas.animation("nope").is_some());
}

#[test]
fn animation_timing_follows_the_durations() {
    let walk = Atlas::parse(ATLAS, blank(), "test").animation("walk");
    assert!((walk.duration() - 0.4).abs() < 1e-5);
    assert_eq!(walk.frame_index(0.05), 0);
    assert_eq!(walk.frame_index(0.15), 1);
    assert_eq!(walk.frame_index(0.25), 1);
    assert_eq!(walk.frame_index(0.35), 2);
    assert_eq!(walk.frame_index(0.45), 0);
    assert_eq!(walk.frame_index_with(0.45, false), 2);
    assert!(!walk.done(10.0));
}

#[test]
fn animation_once_stops_at_the_end() {
    let open = Atlas::parse(ATLAS, blank(), "test").animation("open");
    assert!(!open.loops());
    assert!((open.duration() - 0.5).abs() < 1e-5);
    assert_eq!(open.frame_index(3.0), 1);
    assert!(!open.done(0.4));
    assert!(open.done(0.5));
}

#[test]
fn animation_events_fire_once_per_pass() {
    let walk = Atlas::parse(ATLAS, blank(), "test").animation("walk");
    assert!(walk.fired("step", 0.0, 0.01));
    assert!(!walk.fired("step", 0.01, 0.29));
    assert!(walk.fired("step", 0.29, 0.31));
    assert!(walk.fired("step", 0.39, 0.41));
    assert!(!walk.fired("step", 1.12, 1.18));
    assert!(walk.fired("step", 1.1, 1.2));
    assert!(!walk.fired("jump", 0.0, 10.0));
    let mut steps = 0;
    let mut t = 0.0f32;
    while t < 0.8 - 1e-4 {
        steps += walk.fired("step", t, t + 0.01) as i32;
        t += 0.01;
    }
    assert_eq!(steps, 4);
}

#[test]
fn atlas_sockets_belong_to_frames() {
    let atlas = Atlas::parse(ATLAS, blank(), "test");
    let walk = atlas.animation("walk");
    let hand = atlas.socket(&walk.frame(0.15), "hand").unwrap();
    assert_eq!(hand.offset, vec2(6.0, -10.0));
    assert!((hand.angle - PI / 2.0).abs() < 1e-5);
    assert!(atlas.socket(&walk.frame(0.0), "hand").is_none());
    assert!(atlas.socket(&walk.frame(0.15), "foot").is_none());
    assert_eq!(atlas.socket(&atlas.sprite("big"), "tip").unwrap().offset, vec2(4.0, 0.0));
    assert!(atlas.socket(&blank().full(Vec2::ZERO), "hand").is_none());
}

#[test]
fn atlas_reads_packed_sprites() {
    let hero = SpriteFile {
        size: [4, 4],
        pivot: vec2(2.0, 4.0),
        palette: vec![
            SpriteColor { name: "clear".into(), ..Default::default() },
            SpriteColor { name: "red".into(), color: Color::new(1.0, 0.0, 0.0, 1.0), emit: 0.0 },
        ],
        layers: vec![layer("art", "pixels")],
        frames: vec![SpriteFrame { duration: 100 }, SpriteFrame { duration: 200 }],
        tags: vec![tag("walk", 0, 1, "forward", false, &[("step", &[1])])],
        ..Default::default()
    };
    let packed = pack_sprites(&[("hero".into(), hero)], 1);
    let image = Texture::from_pixels(packed.image.width as u32, packed.image.height as u32, packed.image.color, Filter::Nearest);
    let atlas = Atlas::parse(&packed.json, image, "packed");
    assert!(atlas.has("hero_walk_0"));
    assert!(atlas.has("hero_walk_1"));
    assert_eq!(atlas.sprite("hero_walk_0").pivot, vec2(2.0, 4.0));
    let walk = atlas.animation("hero_walk");
    assert_eq!(walk.count(), 2);
    assert!(!walk.loops());
    assert!((walk.duration() - 0.3).abs() < 1e-5);
    assert!(walk.fired("step", 0.05, 0.15));
}

#[test]
fn atlas_loads_its_normal_map() {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join("AtlasNormals");
    let image = Image { width: 4, height: 4, pixels: vec![200; 64] };
    assert!(save_image(&image, folder.join("sheet.png")));
    assert!(crate::files::write(folder.join("sheet.json"), r#"{"sprites": {"dot": [0, 0, 4, 4, 2, 2]}}"#));
    let plain = Atlas::load(folder.join("sheet.json"));
    assert!(plain.is_some());
    assert!(!plain.image().normals().is_some());
    assert!(save_image(&image, folder.join("sheet_n.png")));
    let lit = Atlas::load(folder.join("sheet.json"));
    assert!(lit.image().normals().is_some());
    assert_eq!(lit.image().normals().width(), 4);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn atlas_loads_a_bitsprite() {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join("AtlasSprite");
    let mut s = small();
    s.palette[3].emit = 1.0;
    assert!(s.save(folder.join("hero.bitsprite")));
    let atlas = Atlas::load(folder.join("hero.bitsprite"));
    assert!(atlas.has("hero_0"));
    assert_eq!(atlas.animation("hero").count(), 3);
    assert!(atlas.image().normals().is_some());
    let _ = std::fs::remove_dir_all(folder);
}

// ---------------------------------------------------------------- textures

fn sample() -> Image {
    Image { width: 2, height: 2, pixels: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128] }
}

#[test]
fn image_files_round_trip() {
    let folder = std::env::temp_dir().join("BitMotorRustTests").join("Images");
    for name in ["a.png", "a.bmp"] {
        assert!(save_image(&sample(), folder.join(name)));
        let back = load_image(folder.join(name)).unwrap();
        assert_eq!((back.width, back.height), (2, 2));
        assert_eq!(back.pixels, sample().pixels, "{name}");
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn image_rejects_garbage() {
    assert!(decode_image(&[1, 2, 3, 4, 5]).is_err());
    assert!(decode_image(&[]).is_err());
}

#[test]
fn texture_loads_from_a_file() {
    let png = std::env::temp_dir().join("BitMotorRustTests").join("Texture.png");
    assert!(save_image(&sample(), &png));
    let texture = Texture::load(&png, Filter::Linear);
    assert!(texture.is_some());
    assert_eq!(texture.width(), 2);
    assert_eq!(texture.size(), vec2(2.0, 2.0));
    assert_eq!(texture.filter(), Filter::Linear);
    let copy = texture.clone();
    assert_eq!(copy, texture);
    let _ = std::fs::remove_file(png);
}

#[test]
fn texture_failures_stay_empty() {
    assert!(!Texture::NONE.is_some());
    assert!(!Texture::load(std::env::temp_dir().join("BitMotorRustTests/Missing.png"), Filter::Nearest).is_some());
    assert!(!Texture::from_pixels(2, 2, vec![0; 3], Filter::Nearest).is_some());
    assert_eq!(Texture::NONE.width(), 0);
    assert_eq!(Texture::from_pixels(1, 1, vec![9; 4], Filter::Nearest).height(), 1);
}

// ---------------------------------------------------------------- lights

#[test]
fn light_follows_the_camera() {
    let camera = Camera2D { position: vec2(100.0, 100.0), zoom: 2.0, ..Default::default() };
    let l = light::make_light(
        &Light2D { position: vec2(110.0, 100.0), height: 10.0, radius: 50.0, color: colors::RED, intensity: 0.5 },
        &camera,
    );
    let at = camera.to_screen(vec2(110.0, 100.0));
    assert_eq!((l.x, l.y), (at.x, at.y));
    assert_eq!(l.radius, 100.0);
    assert_eq!(l.height, 20.0);
    assert_eq!(l.r, 0.5);
    assert_eq!(l.g, 0.0);
}

#[test]
fn lights_queue_for_one_frame() {
    sprite::reset();
    light::draw(&Light2D { radius: 30.0, ..Default::default() });
    light::draw(&Light2D { radius: 0.0, ..Default::default() });
    light::draw(&Light2D { intensity: 0.0, ..Default::default() });
    assert_eq!(light::STATE.with(|s| s.borrow().lights.len()), 1);
    sprite::reset();
    assert_eq!(light::STATE.with(|s| s.borrow().lights.len()), 0);
}

#[test]
fn lighting_settings_stay() {
    assert!(!lighting::enabled());
    lighting::enable(true);
    lighting::set_ambient(colors::NAVY);
    lighting::set_stepped(true);
    lighting::set_bloom(-1.0, 0.8);
    assert!(lighting::enabled());
    assert_eq!(lighting::ambient(), colors::NAVY);
    assert!(lighting::stepped());
    assert_eq!(lighting::bloom(), 0.0);
    lighting::set_bloom(0.6, 0.9);
    assert_eq!(lighting::bloom_threshold(), 0.9);
    light::set_effects(ScreenEffects { vignette: 0.3, saturation: 1.2, ..Default::default() });
    assert_eq!(light::effects().vignette, 0.3);
    assert_eq!(light::effects().grain, 0.0);
    lighting::enable(false);
    lighting::set_stepped(false);
    lighting::set_bloom(0.0, 0.8);
    light::set_effects(ScreenEffects::default());
}

#[test]
fn flash_fades_and_respects_the_setting() {
    light::flash(colors::RED, 0.5);
    assert_eq!(light::flash_amount(), 1.0);
    assert_eq!(light::flash_color(), colors::RED);
    light::advance_flash(0.25);
    assert!((light::flash_amount() - 0.5).abs() < 1e-5);
    light::advance_flash(1.0);
    assert_eq!(light::flash_amount(), 0.0);
    crate::settings::edit(|s| s.flashes = false);
    light::flash(colors::WHITE, 1.0);
    assert_eq!(light::flash_amount(), 0.0);
    crate::settings::edit(|s| s.flashes = true);
}

// ---------------------------------------------------------------- particles

#[test]
fn particles_live_their_life() {
    crate::time::reset(60);
    let mut p = Particles::default();
    let style = ParticleStyle { life: 0.5.into(), speed: 60.0.into(), direction: 0.0, spread: 0.0, ..Default::default() };
    p.emit(&style, vec2(10.0, 10.0), 5);
    assert_eq!(p.count(), 5);
    step(&mut p, 15);
    assert_eq!(p.count(), 5);
    step(&mut p, 16);
    assert_eq!(p.count(), 0);
}

#[test]
fn particles_move_with_speed_gravity_and_drag() {
    crate::time::reset(60);
    let mut p = Particles::default();
    let right = ParticleStyle {
        life: 10.0.into(),
        speed: 60.0.into(),
        direction: 0.0,
        spread: 0.0,
        start_size: 4.0.into(),
        end_size: 4.0,
        ..Default::default()
    };
    p.emit(&right, Vec2::ZERO, 1);
    step(&mut p, 30);
    sprite::reset();
    p.draw();
    let q = queue();
    assert_eq!(q.len(), 1);
    assert!((q[0].instance.x - current_camera().to_screen(Vec2::ZERO).x - 30.0).abs() < 1e-3);
    assert_eq!(q[0].instance.width, 4.0);

    let mut falling = Particles::default();
    falling.emit(&ParticleStyle { life: 10.0.into(), speed: 0.0.into(), gravity: vec2(0.0, 100.0), ..Default::default() }, Vec2::ZERO, 1);
    let mut dragged = Particles::default();
    dragged.emit(&ParticleStyle { drag: 3.0, ..right.clone() }.with_speed(100.0), Vec2::ZERO, 1);
    let mut free = Particles::default();
    free.emit(&right.clone().with_speed(100.0), Vec2::ZERO, 1);
    step(&mut falling, 60);
    step(&mut dragged, 60);
    step(&mut free, 60);
    sprite::reset();
    falling.draw();
    dragged.draw();
    free.draw();
    let q = queue();
    let origin = current_camera().to_screen(Vec2::ZERO);
    assert!(q[0].instance.y - origin.y > 40.0);
    assert!(q[1].instance.x - origin.x < q[2].instance.x - origin.x);
}

trait WithSpeed {
    fn with_speed(self, speed: f32) -> Self;
}
impl WithSpeed for ParticleStyle {
    fn with_speed(mut self, speed: f32) -> Self {
        self.speed = speed.into();
        self
    }
}

#[test]
fn particles_are_deterministic() {
    let smoke = ParticleStyle {
        speed: (10.0, 50.0).into(),
        spread: TAU,
        spin: (-2.0, 2.0).into(),
        random_angle: true,
        ..Default::default()
    };
    let run = |seed: u64| {
        crate::time::reset(60);
        let mut p = Particles::new(100, seed);
        p.emit(&smoke, vec2(50.0, 50.0), 20);
        step(&mut p, 10);
        sprite::reset();
        p.draw();
        queue().iter().map(|s| s.instance.x + s.instance.rotation).collect::<Vec<f32>>()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}

#[test]
fn particles_stop_at_capacity_and_fade() {
    crate::time::reset(60);
    let mut p = Particles::new(10, 1);
    let style = ParticleStyle { life: 1.0.into(), start_color: colors::RED, end_color: colors::BLUE, ..Default::default() };
    p.emit(&style, Vec2::ZERO, 25);
    assert_eq!(p.count(), 10);
    assert_eq!(p.capacity(), 10);
    step(&mut p, 30);
    sprite::reset();
    p.draw();
    let q = queue();
    assert!((q[0].instance.r - 0.5).abs() < 0.02);
    assert!((q[0].instance.b - 0.5).abs() < 0.02);
    p.clear();
    assert_eq!(p.count(), 0);
    sprite::reset();
}

// ---------------------------------------------------------------- camera and sprites

#[test]
fn camera_centres_its_position() {
    let mut camera = Camera2D { position: vec2(100.0, 50.0), ..Default::default() };
    assert!(near(camera.to_screen(vec2(100.0, 50.0)), crate::screen::center()));
    let d = |c: &Camera2D| c.to_screen(vec2(110.0, 50.0)) - c.to_screen(vec2(100.0, 50.0));
    assert!(near(d(&camera), vec2(10.0, 0.0)));
    camera.zoom = 2.0;
    assert!(near(d(&camera), vec2(20.0, 0.0)));
    camera.zoom = 1.0;
    camera.rotation = PI / 2.0;
    assert!(near(d(&camera), vec2(0.0, -10.0)));
}

#[test]
fn camera_to_world_undoes_to_screen() {
    let camera = Camera2D {
        position: vec2(-30.0, 12.0),
        zoom: 3.0,
        rotation: 0.7,
        trauma: 0.6,
        shake_time: 4.2,
        ..Default::default()
    };
    for world in [vec2(0.0, 0.0), vec2(55.0, -20.0), vec2(-300.0, 400.0)] {
        assert!(near(camera.to_world(camera.to_screen(world)), world));
    }
}

#[test]
fn camera_shake_grows_and_fades() {
    crate::time::reset(60);
    let mut camera = Camera2D::default();
    assert_eq!(camera.shake_offset(), Vec2::ZERO);
    camera.add_shake(0.5);
    camera.add_shake(0.8);
    assert_eq!(camera.trauma, 1.0);
    camera.shake_time = 1.3;
    assert!(camera.shake_offset().length() > 0.0);
    assert!(camera.shake_offset().length() <= camera.max_shake * 1.5);
    let copy = camera;
    assert_eq!(copy.shake_offset(), camera.shake_offset());
    for _ in 0..45 {
        crate::time::begin_update();
        camera.update();
    }
    assert_eq!(camera.trauma, 0.0);
    assert_eq!(camera.shake_offset(), Vec2::ZERO);
    assert_eq!(camera.shake_angle(), 0.0);
}

#[test]
fn sprite_instance_uses_region_and_options() {
    let texture = solid(32);
    let mut sprite = Sprite2D {
        region: Region { source: texture, area: Rect::new(8.0, 0.0, 16.0, 8.0), pivot: vec2(4.0, 8.0), ..Default::default() },
        position: vec2(50.0, 60.0),
        scale: vec2(2.0, 1.0),
        flip: true,
        flash: 3.0,
        color: colors::RED,
        ..Default::default()
    };
    let s = sprite::make_instance(&sprite, None);
    assert_eq!((s.x, s.y), (50.0, 60.0));
    assert_eq!(s.width, -32.0);
    assert_eq!(s.height, 8.0);
    assert_eq!(s.u, 8.0);
    assert_eq!(s.u_width, 16.0);
    assert_eq!(s.pivot_x, 0.25);
    assert_eq!(s.pivot_y, 1.0);
    assert_eq!(s.flash, 1.0);
    assert_eq!(s.g, 0.0);
    sprite.origin = Some(vec2(0.5, 0.5));
    assert_eq!(sprite::make_instance(&sprite, None).pivot_x, 0.5);
}

#[test]
fn sprite_instance_follows_the_camera() {
    let texture = solid(8);
    let camera = Camera2D { position: vec2(100.0, 100.0), zoom: 2.0, rotation: 0.5, ..Default::default() };
    let sprite = Sprite2D { region: texture.full(Vec2::ZERO), position: vec2(110.0, 100.0), rotation: 0.25, ..Default::default() };
    let s = sprite::make_instance(&sprite, Some(&camera));
    assert!(near(vec2(s.x, s.y), camera.to_screen(vec2(110.0, 100.0))));
    assert_eq!(s.width, 16.0);
    assert!((s.rotation + 0.25).abs() < 1e-6);
}

#[test]
fn sprites_sort_by_layer_and_depth() {
    let (a, b) = (solid(4), solid(4));
    let queued = |t: &Texture, layer: Layer, depth: f32, x: f32| QueuedSprite {
        instance: SpriteInstance { x, ..Default::default() },
        source: t.clone(),
        layer,
        depth,
    };
    let queue = vec![
        queued(&a, Layer::Hud, 0.0, 1.0),
        queued(&a, Layer::World, 5.0, 2.0),
        queued(&b, Layer::World, 1.0, 3.0),
        queued(&b, Layer::World, 5.0, 4.0),
        queued(&a, Layer::Background, 9.0, 5.0),
        queued(&a, Layer::Overlay, -100.0, 6.0),
        queued(&a, Layer::Overlay, 100.0, 7.0),
    ];
    let mut instances = Vec::new();
    let mut batches: Vec<SpriteBatch> = Vec::new();
    sprite::build_sprites(&queue, &mut instances, &mut batches);
    let order: Vec<f32> = instances.iter().map(|s| s.x).collect();
    assert_eq!(order, vec![5.0, 3.0, 2.0, 4.0, 6.0, 7.0, 1.0]);
    assert_eq!(batches.len(), 6);
    assert_eq!(batches[4].count, 2);
    assert_eq!(batches[4].first, 4);
    assert_eq!(batches[1].source, b);
}

#[test]
fn draw_queues_until_the_frame_resets() {
    sprite::reset();
    let texture = solid(4);
    sprite::draw(&Sprite2D { region: texture.full(Vec2::ZERO), ..Default::default() });
    sprite::draw(&Sprite2D::default());
    sprite::draw(&Sprite2D { region: texture.full(Vec2::ZERO), layer: Layer::Hud, ..Default::default() });
    assert_eq!(queue().len(), 2);
    set_camera(&Camera2D { zoom: 4.0, ..Default::default() });
    assert_eq!(current_camera().zoom, 4.0);
    sprite::reset();
    assert!(queue().is_empty());
    assert_eq!(current_camera().zoom, 1.0);
}

#[test]
fn render_textures_take_their_own_draws() {
    sprite::reset();
    let minimap = RenderTexture::new(64, 32, Filter::Nearest);
    assert!(minimap.is_some());
    assert_eq!(minimap.size(), vec2(64.0, 32.0));
    assert!(minimap.source().0.as_ref().unwrap().target);
    assert!(!RenderTexture::new(0, 10, Filter::Nearest).is_some());
    let dot = solid(2);
    let draw = |at: Vec2, layer: Layer| {
        sprite::draw(&Sprite2D { region: dot.full(Vec2::ZERO), position: at, layer, ..Default::default() })
    };
    draw(vec2(1.0, 1.0), Layer::Hud);
    minimap.begin(colors::BLACK);
    assert!(near(current_camera().to_screen(vec2(5.0, 6.0)), vec2(5.0, 6.0)));
    draw(vec2(5.0, 6.0), Layer::World);
    draw(vec2(7.0, 8.0), Layer::Hud);
    let other = RenderTexture::new(8, 8, Filter::Nearest);
    other.begin(colors::BLACK);
    assert_eq!(targets_len(), 1);
    minimap.end();
    assert_eq!(queue().len(), 1);
    draw(vec2(2.0, 2.0), Layer::Hud);
    assert_eq!(queue().len(), 2);
    STATE.with(|s| {
        let s = s.borrow();
        let d = &s.targets[0];
        assert_eq!(&d.target, minimap.source());
        assert!(d.clear);
        assert_eq!(d.clear_color, colors::BLACK);
        assert_eq!(d.queue.len(), 2);
        assert!(near(vec2(d.queue[0].instance.x, d.queue[0].instance.y), vec2(5.0, 6.0)));
    });
    minimap.resume();
    draw(vec2(1.0, 1.0), Layer::World);
    assert!(!STATE.with(|s| s.borrow().targets[1].clear));
    crate::screen::clear(colors::NAVY);
    STATE.with(|s| {
        let s = s.borrow();
        assert!(s.targets[1].clear);
        assert_eq!(s.targets[1].clear_color, colors::NAVY);
    });
    minimap.end();
    assert!(STATE.with(|s| s.borrow().targets[1].queue.is_empty()));
    assert_eq!(queue().len(), 2);
    sprite::draw(&Sprite2D { region: minimap.full(Vec2::ZERO), position: vec2(200.0, 10.0), layer: Layer::Hud, ..Default::default() });
    assert_eq!(queue().len(), 3);
    sprite::reset();
    assert_eq!(targets_len(), 0);
}

#[test]
fn hud_sprites_are_clipped() {
    sprite::reset();
    let texture = solid(4);
    let last = || queue().last().unwrap().instance;
    let mut sprite = Sprite2D {
        region: texture.full(Vec2::ZERO),
        position: Vec2::ZERO,
        scale: vec2(10.0, 10.0),
        layer: Layer::Hud,
        ..Default::default()
    };
    assert!(sprite::clip().is_none());
    sprite::push_clip(Rect::new(10.0, 10.0, 20.0, 40.0));
    sprite::draw(&sprite);
    assert_eq!(queue().len(), 1);
    let s = last();
    assert_eq!((s.x, s.y, s.width, s.height), (10.0, 10.0, 20.0, 30.0));
    assert_eq!((s.u, s.u_width, s.v, s.v_height), (1.0, 2.0, 1.0, 3.0));
    assert_eq!(s.pivot_x, 0.0);
    sprite::push_clip(Rect::new(0.0, 0.0, 15.0, 15.0));
    assert_eq!(sprite::clip(), Some(Rect::new(10.0, 10.0, 5.0, 5.0)));
    sprite::draw(&sprite);
    assert_eq!(last().width, 5.0);
    sprite::draw(&Sprite2D { region: texture.full(Vec2::ZERO), position: vec2(100.0, 100.0), layer: Layer::Hud, ..Default::default() });
    assert_eq!(queue().len(), 2);
    sprite::pop_clip();
    sprite::draw(&Sprite2D { region: texture.full(Vec2::ZERO), position: vec2(100.0, 100.0), ..Default::default() });
    assert_eq!(queue().len(), 3);
    sprite.rotation = 0.5;
    sprite::draw(&sprite);
    assert_eq!(last().width, 40.0);
    sprite::pop_clip();
    assert!(sprite::clip().is_none());
    sprite.rotation = 0.0;
    sprite.flip = true;
    sprite.position = vec2(40.0, 0.0);
    sprite::push_clip(Rect::new(0.0, 0.0, 10.0, 40.0));
    sprite::draw(&sprite);
    let s = last();
    assert_eq!((s.x, s.width, s.u, s.u_width, s.pivot_x), (0.0, -10.0, 3.0, 1.0, 1.0));
    sprite::pop_clip();
    sprite::pop_clip();
    sprite::reset();
}

#[test]
fn mipmap_levels_average_two_by_two() {
    let pixels: Vec<u8> = [[0, 0, 0, 255], [255, 255, 255, 255], [255, 0, 0, 255], [0, 0, 255, 255]].concat();
    let (half, w, h) = super::texture::half_size(&pixels, 2, 2);
    assert_eq!((w, h), (1, 1));
    assert_eq!(half, vec![128, 64, 128, 255]);
    // An odd side repeats its last column: 3x1 gives one pixel from the first two.
    let (half, w, h) = super::texture::half_size(&[10, 10, 10, 10, 20, 20, 20, 20, 90, 90, 90, 90], 3, 1);
    assert_eq!((w, h, half), (1, 1, vec![15, 15, 15, 15]));
}
