//! A sprite sheet: atlas.json next to its image (atlas.png), and optionally atlas_n.png (normals).
//!     let atlas = Atlas::load("atlas.json");                    // relative paths: files::asset_path
//!     let coin = atlas.sprite("coin");
//!     let walk = atlas.animation("hero_walk");                   // hero_walk_0, hero_walk_1...
//!     sprite::draw(&Sprite2D { region: walk.frame(time), position: feet, ..Default::default() });
//!     if walk.fired("step", last_time, time) { play_step(); }   // events marked in the sprite
//!     if let Some(hand) = atlas.socket(&walk.frame(time), "hand") { draw_sword(feet + hand.offset); }
//!
//! atlas.json: {"filter": "nearest" | "linear", "sprites": {"name": [x, y, w, h, pivotX, pivotY, density?]},
//!              "animations": {"name": fps | {"fps", "loop", "durations": [ticks...], "events": {"hit": [frame]}}},
//!              "sockets": {"sprite": {"hand": [x, y, angle?]}}}

use super::texture::{Filter, Region, Texture};
use crate::math::{Rect, Vec2, PI};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

/// Attachment point of one frame: where a weapon goes, where an arrow comes out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Socket {
    /// From the pivot, in screen pixels at scale 1 (negate x when the sprite is drawn with flip).
    pub offset: Vec2,
    /// Direction of its bone in radians: 0 points right, PI/2 down (with flip: PI - angle).
    pub angle: f32,
}

struct Frame {
    area: Rect,
    pivot: Vec2,
    density: f32,
}

#[derive(Clone)]
struct AnimationInfo {
    fps: f32,
    looping: bool,
    ticks: Vec<i32>,
    events: Vec<(String, i32)>,
}

struct AtlasData {
    source: String,
    image: Texture,
    frames: Vec<Frame>,
    ids: HashMap<String, usize>,
    animations: HashMap<String, AnimationInfo>,
    sockets: BTreeMap<usize, BTreeMap<String, Socket>>,
    warned: RefCell<HashSet<String>>,
}

impl AtlasData {
    fn warn_once(&self, what: &str, name: &str) {
        if self.warned.borrow_mut().insert(format!("{what}:{name}")) {
            crate::warn!("{}: unknown {what} '{name}'", self.source);
        }
    }
    fn region(&self, id: usize) -> Region {
        let f = &self.frames[id];
        Region { source: self.image.clone(), area: f.area, pivot: f.pivot, density: f.density, id: id as i32 }
    }
}

/// "hero_walk_12" -> ("hero_walk", 12); names without a numeric suffix get -1.
fn split_number(name: &str) -> (&str, i64) {
    let Some(underscore) = name.rfind('_') else { return (name, -1) };
    let digits = &name[underscore + 1..];
    if digits.is_empty() || digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return (name, -1);
    }
    (&name[..underscore], digits.parse().unwrap_or(-1))
}

fn number(v: Option<&Value>, fallback: f32) -> f32 {
    v.and_then(Value::as_f64).map_or(fallback, |n| n as f32)
}

fn ticks_of(ticks: &[i32], frame: i32) -> i32 {
    if frame >= 0 && (frame as usize) < ticks.len() { ticks[frame as usize] } else { 1 }
}

#[derive(Clone, Default)]
pub struct Atlas(Option<Rc<AtlasData>>);

impl Atlas {
    /// From JSON text and an already loaded image. An empty atlas (logged) if it is not one.
    pub fn parse(text: &str, image: Texture, source: &str) -> Atlas {
        let json: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => Value::Null,
        };
        let Some(sprites) = json.get("sprites").and_then(Value::as_object) else {
            crate::error!("{source}: not an atlas (broken JSON or no \"sprites\")");
            return Atlas(None);
        };
        let mut names: Vec<&String> = sprites.keys().collect();
        names.sort_by(|a, b| split_number(a).cmp(&split_number(b)));
        let mut data = AtlasData {
            source: source.to_string(),
            image,
            frames: Vec::new(),
            ids: HashMap::new(),
            animations: HashMap::new(),
            sockets: BTreeMap::new(),
            warned: RefCell::new(HashSet::new()),
        };
        for name in names {
            let Some(v) = sprites[name].as_array().filter(|v| v.len() >= 4) else {
                crate::warn!("{source}: sprite '{name}' needs [x, y, w, h, pivotX, pivotY]");
                continue;
            };
            let n = |i: usize, f: f32| number(v.get(i), f);
            let frame = Frame {
                area: Rect::new(n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 0.0)),
                pivot: if v.len() >= 6 { Vec2::new(n(4, 0.0), n(5, 0.0)) } else { Vec2::ZERO },
                density: if v.len() >= 7 { n(6, 1.0).max(0.01) } else { 1.0 },
            };
            data.ids.insert(name.clone(), data.frames.len());
            data.frames.push(frame);
        }
        if let Some(animations) = json.get("animations").and_then(Value::as_object) {
            for (name, v) in animations {
                let mut info = AnimationInfo { fps: 8.0, looping: true, ticks: Vec::new(), events: Vec::new() };
                if let Some(fps) = v.as_f64() {
                    info.fps = fps as f32;
                } else if v.is_object() {
                    info.fps = number(v.get("fps"), 8.0);
                    info.looping = v.get("loop").and_then(Value::as_bool).unwrap_or(true);
                    if let Some(d) = v.get("durations").and_then(Value::as_array) {
                        info.ticks = d.iter().map(|t| (t.as_f64().unwrap_or(1.0) as i32).max(1)).collect();
                    }
                    if let Some(events) = v.get("events").and_then(Value::as_object) {
                        for (event, frames) in events {
                            for frame in frames.as_array().into_iter().flatten() {
                                if let Some(f) = frame.as_i64() {
                                    info.events.push((event.clone(), f as i32));
                                }
                            }
                        }
                    }
                }
                data.animations.insert(name.clone(), info);
            }
        }
        if let Some(sockets) = json.get("sockets").and_then(Value::as_object) {
            for (sprite, list) in sockets {
                let (Some(&id), Some(list)) = (data.ids.get(sprite), list.as_object()) else { continue };
                let density = data.frames[id].density;
                for (name, v) in list {
                    let Some(v) = v.as_array().filter(|v| v.len() >= 2) else { continue };
                    let socket = Socket {
                        offset: Vec2::new(number(v.first(), 0.0), number(v.get(1), 0.0)) * (1.0 / density),
                        angle: number(v.get(2), 0.0) * PI / 180.0,
                    };
                    data.sockets.entry(id).or_default().insert(name.clone(), socket);
                }
            }
        }
        Atlas(Some(Rc::new(data)))
    }

    /// Reads the JSON and its image (same name, .png). A .bitsprite is baked and packed on the spot. An empty
    /// atlas (logged) if it fails.
    pub fn load(path: impl AsRef<Path>) -> Atlas {
        let path = path.as_ref();
        let full = if path.is_relative() { crate::files::asset_path(path) } else { path.to_path_buf() };
        let Some(text) = crate::files::read(&full) else {
            crate::error!("Cannot read the atlas {}", full.display());
            return Atlas(None);
        };
        let file_name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if full.extension().is_some_and(|e| e == "bitsprite") {
            let Some(sprite) = super::sprite_file::SpriteFile::parse(&text, &file_name) else { return Atlas(None) };
            let stem = full.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let packed = super::sprite_file::pack_sprites(&[(stem, sprite.clone())], 1);
            let filter = if sprite.filter == "linear" { Filter::Linear } else { Filter::Nearest };
            let (w, h) = (packed.image.width as u32, packed.image.height as u32);
            let image = Texture::from_pixels(w, h, packed.image.color, filter);
            if !image.is_some() {
                return Atlas(None);
            }
            image.set_normals(&Texture::from_pixels(w, h, packed.image.normals, filter));
            return Atlas::parse(&packed.json, image, &file_name);
        }
        let linear = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("filter").and_then(Value::as_str).map(|f| f == "linear"))
            .unwrap_or(false);
        let filter = if linear { Filter::Linear } else { Filter::Nearest };
        let image = Texture::load(full.with_extension("png"), filter);
        if !image.is_some() {
            return Atlas(None);
        }
        let stem = full.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let normals = full.with_file_name(format!("{stem}_n.png"));
        if crate::files::exists(&normals) {
            image.set_normals(&Texture::load(&normals, filter));
        }
        let atlas = Atlas::parse(&text, image, &file_name);
        if let Some(d) = &atlas.0 {
            crate::info!("Atlas {file_name}: {} sprites", d.frames.len());
        }
        atlas
    }

    /// A sprite by name. An unknown name warns once and gives an empty Region (draws nothing).
    pub fn sprite(&self, name: &str) -> Region {
        let Some(d) = &self.0 else { return Region::default() };
        match d.ids.get(name) {
            Some(&id) => d.region(id),
            None => {
                d.warn_once("sprite", name);
                Region::default()
            }
        }
    }
    pub fn has(&self, name: &str) -> bool {
        self.0.as_ref().is_some_and(|d| d.ids.contains_key(name))
    }
    /// "name" gathers name_0, name_1... in order (or just "name" as one frame). Warns if there is none.
    pub fn animation(&self, name: &str) -> Animation {
        let mut animation = Animation::default();
        let Some(d) = &self.0 else { return animation };
        if let Some(&first) = d.ids.get(&format!("{name}_0")) {
            animation.first = first;
            while d.ids.contains_key(&format!("{name}_{}", animation.count)) {
                animation.count += 1;
            }
        } else if let Some(&single) = d.ids.get(name) {
            animation.first = single;
            animation.count = 1;
        } else {
            d.warn_once("animation", name);
            return animation;
        }
        if let Some(info) = d.animations.get(name) {
            animation.fps = info.fps;
            animation.looping = info.looping;
            animation.ticks = info.ticks.clone();
            animation.events = info.events.clone();
        }
        animation.data = Some(d.clone());
        animation
    }
    /// The socket `name` of a frame of this atlas; None if that frame does not have it.
    pub fn socket(&self, frame: &Region, name: &str) -> Option<Socket> {
        let d = self.0.as_ref()?;
        if frame.id < 0 || frame.source != d.image {
            return None;
        }
        d.sockets.get(&(frame.id as usize))?.get(name).copied()
    }
    /// Every sprite name, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.0.as_ref().map(|d| d.ids.keys().cloned().collect()).unwrap_or_default();
        names.sort();
        names
    }
    pub fn image(&self) -> Texture {
        self.0.as_ref().map_or(Texture::NONE, |d| d.image.clone())
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

/// Frames of an animation and how they play, as authored: frame(time) picks the one for `time` seconds since
/// it started. It keeps no time of its own, so one Animation serves every entity that uses it.
#[derive(Clone)]
pub struct Animation {
    data: Option<Rc<AtlasData>>,
    first: usize,
    count: i32,
    fps: f32,
    looping: bool,
    ticks: Vec<i32>,
    events: Vec<(String, i32)>,
}

impl Default for Animation {
    fn default() -> Self {
        Self { data: None, first: 0, count: 0, fps: 8.0, looping: true, ticks: Vec::new(), events: Vec::new() }
    }
}

impl Animation {
    fn total_ticks(&self) -> i32 {
        (0..self.count).map(|i| ticks_of(&self.ticks, i)).sum::<i32>().max(1)
    }
    /// The frame number (0..count-1) for that time.
    pub fn frame_index_with(&self, seconds: f32, looping: bool) -> i32 {
        if self.count <= 0 {
            return 0;
        }
        let total = self.total_ticks();
        let mut tick = if self.fps > 0.0 { (seconds.max(0.0) * self.fps).floor() as i32 } else { 0 };
        tick = if looping { tick % total } else { tick.min(total - 1) };
        let mut frame = 0;
        while frame < self.count - 1 && tick >= ticks_of(&self.ticks, frame) {
            tick -= ticks_of(&self.ticks, frame);
            frame += 1;
        }
        frame
    }
    pub fn frame_index(&self, seconds: f32) -> i32 {
        self.frame_index_with(seconds, self.looping)
    }
    /// The frame `seconds` after the start, looping or stopping on the last frame as authored.
    pub fn frame(&self, seconds: f32) -> Region {
        self.frame_with(seconds, self.looping)
    }
    pub fn frame_with(&self, seconds: f32, looping: bool) -> Region {
        match &self.data {
            Some(d) if self.count > 0 => d.region(self.first + self.frame_index_with(seconds, looping) as usize),
            _ => Region::default(),
        }
    }
    /// Seconds of one pass.
    pub fn duration(&self) -> f32 {
        if self.count <= 0 || self.fps <= 0.0 { 0.0 } else { self.total_ticks() as f32 / self.fps }
    }
    /// A one-shot animation has finished. Looping ones never do.
    pub fn done(&self, seconds: f32) -> bool {
        !self.looping && seconds >= self.duration()
    }
    /// True if `event` starts between `from` (included) and `to` (excluded): call it each update with the
    /// previous and the current time, so it fires exactly once per pass.
    pub fn fired(&self, event: &str, from: f32, to: f32) -> bool {
        if self.count <= 0 || self.fps <= 0.0 || to <= from {
            return false;
        }
        let period = self.duration();
        for (name, frame) in &self.events {
            if name != event || *frame < 0 || *frame >= self.count {
                continue;
            }
            let start: i32 = (0..*frame).map(|i| ticks_of(&self.ticks, i)).sum();
            let at = start as f32 / self.fps;
            if !self.looping {
                if from <= at && at < to {
                    return true;
                }
                continue;
            }
            let passes = ((from - at) / period).ceil();
            let mut when = at + passes.max(0.0) * period;
            while when < to {
                if when >= from {
                    return true;
                }
                when += period;
            }
        }
        false
    }
    pub fn count(&self) -> i32 {
        self.count
    }
    pub fn fps(&self) -> f32 {
        self.fps
    }
    pub fn loops(&self) -> bool {
        self.looping
    }
    pub fn is_some(&self) -> bool {
        self.count > 0
    }
}
