//! What each fuzz target does with its bytes. A panic, an abort, a hang or too much memory is a failure;
//! rejecting the input is fine.
use bitmotor_audio::{detail as audio, parse_note, NoteEntry, Song};
use bitmotor_core::render::model::{modeling, ModelFile};
use bitmotor_core::render::texture::decode_image;
use bitmotor_core::render::SpriteFile;
use bitmotor_core::{data, math::Vec2, Color};
use bitmotor_ui::text::{self, detail as fonts, TtfOptions};
use bitmotor_ui::TextStyle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Entry {
    name: String,
    value: f32,
    list: Vec<i32>,
    #[serde(rename = "Where")]
    place: Vec2,
    tint: Color,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Document {
    version: i32,
    entries: Vec<Entry>,
    table: BTreeMap<String, f32>,
    note: Option<String>,
}

fn text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok()
}

/// Any JSON through Document and data::from_json.
pub fn data(bytes: &[u8]) {
    let Some(t) = text(bytes) else { return };
    let mut doc = data::parse_document("fuzz", t);
    if doc.ok() {
        for key in doc.keys() {
            let _ = doc.get::<String>(&key, String::new());
        }
        if let Some(value) = data::from_json::<Document>(t) {
            let _ = data::to_json(&value);
        }
    }
}

/// .bitmusic, then a little of it rendered.
pub fn song(bytes: &[u8]) {
    let Some(t) = text(bytes) else { return };
    if let Some(song) = Song::parse(t, "fuzz") {
        let _ = audio::render_song(&song, 0.05);
        let _ = data::to_json(&song);
    }
}

/// The note cells of a song.
pub fn notes(bytes: &[u8]) {
    let Some(t) = text(bytes) else { return };
    let _ = NoteEntry::parse(t);
    let _ = parse_note(t);
}

/// .bitmodel, then exported again.
pub fn model(bytes: &[u8]) {
    let Some(t) = text(bytes) else { return };
    if let Some(model) = ModelFile::parse(t, "fuzz") {
        let _ = model.to_json();
        let _ = modeling::export_glb(&model);
        let _ = modeling::export_obj(&model, "model.mtl", "", 0.0);
    }
}

/// .bitsprite, its first frame baked.
pub fn sprite(bytes: &[u8]) {
    let Some(t) = text(bytes) else { return };
    if let Some(sprite) = SpriteFile::parse(t, "fuzz") {
        if !sprite.frames.is_empty() {
            let _ = sprite.bake(0);
        }
        let _ = sprite.to_json();
    }
}

/// .glb or .gltf text.
pub fn gltf(bytes: &[u8]) {
    let _ = modeling::import_gltf(bytes, &|_| None, "fuzz");
}

/// .obj, with the part after a NUL byte as its .mtl.
pub fn obj(bytes: &[u8]) {
    let t = String::from_utf8_lossy(bytes);
    let (obj, mtl) = t.split_once('\0').unwrap_or((&t, ""));
    let _ = modeling::import_obj(obj, mtl, "fuzz");
}

/// WAV, FLAC, MP3 or OGG.
pub fn audio(bytes: &[u8]) {
    let _ = audio::decode_audio(bytes);
}

/// PNG and the other formats the engine reads.
pub fn image(bytes: &[u8]) {
    let _ = decode_image(bytes);
}

/// TTF/OTF baking.
pub fn font(bytes: &[u8]) {
    let _ = fonts::bake_ttf(bytes, &TtfOptions { size: 12.0, ..Default::default() });
}

/// UTF-8 and rich-text markup.
pub fn text_markup(bytes: &[u8]) {
    let t = String::from_utf8_lossy(bytes);
    let _ = fonts::encode(&fonts::decode(&t));
    let _ = text::strip(&t);
    let _ = text::rich_layout(&t, Vec2::ZERO, &TextStyle::default(), 120.0);
    let _ = text::wrap(&t, 80.0, &TextStyle::default());
}
