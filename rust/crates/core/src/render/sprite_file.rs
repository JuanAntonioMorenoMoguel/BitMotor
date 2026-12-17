//! A .bitsprite file: one sprite as BitSprite edits it (layers of pixels and of pieces, frames, cels, tags), the
//! format in docs/BitSprite.md. Games usually do not touch it: `Atlas::load("hero.bitsprite")` bakes and packs it,
//! and `bitsprite pack` writes the atlas.json + atlas.png + atlas_n.png that `Atlas::load` reads in a release.
//!     let hero = SpriteFile::load("sprites/hero.bitsprite").unwrap();
//!     let first = hero.bake(0);                                   // colour + normals of frame 0
//!     let atlas = pack_sprites(&[("hero".into(), hero)], 1);      // atlas.json text and its two images
//! Everything here is deterministic: the same file gives the same bytes on every machine.

use crate::colors::Color;
use crate::math::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

const MAX_CANVAS: i32 = 4096;

/// One entry of the indexed palette, which is also a material: pixels store its index and pieces name it.
/// Index 0 is always transparent, whatever it says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteColor {
    pub name: String,
    pub color: Color,
    /// 0..1: how much it glows by itself, without lights (the alpha of atlas_n.png).
    pub emit: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteLayer {
    pub name: String,
    /// "pixels", "pieces" or "group" (a folder: layers inside it name it in parent).
    pub kind: String,
    /// Index of the group this layer is in; -1 at the top level.
    pub parent: i32,
    pub visible: bool,
    pub opacity: f32,
    /// Only for the editor: the layer cannot be changed.
    pub locked: bool,
    /// A pixels layer as a flat height, in pixels, above what is under it (for the normals of later pieces).
    pub height: f32,
    /// A reference image (a sketch to trace over): drawn in the editor, never baked.
    pub reference: bool,
}

impl Default for SpriteLayer {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "pixels".into(),
            parent: -1,
            visible: true,
            opacity: 1.0,
            locked: false,
            height: 0.0,
            reference: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteFrame {
    /// Milliseconds.
    pub duration: i32,
}

impl Default for SpriteFrame {
    fn default() -> Self {
        Self { duration: 100 }
    }
}

/// A procedural shape: it fills its outline with a material and raises it `height` pixels, which gives the
/// shading and the normals. Coordinates are canvas pixels (0,0 the top-left corner, Y down).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpritePiece {
    /// "box", "ellipsoid", "capsule", "polygon", "line", "pixel" or "paint" (recolours what is already there).
    pub shape: String,
    /// The centre (box, ellipsoid, capsule), the start (line, paint) or the pixel.
    pub at: Vec2,
    /// The end of line and paint; (-1, -1) means the same as at.
    pub to: Vec2,
    /// Width and height (box, ellipsoid, capsule); line: x is the thickness.
    pub size: Vec2,
    /// Corners of a polygon.
    pub points: Vec<Vec2>,
    /// A palette name.
    pub material: String,
    pub height: f32,
    /// Pixels from the edge over which the height rises (0: a flat top with sharp edges).
    pub bevel: f32,
    /// Order inside the cel: higher covers lower. Equal z keeps the list order.
    pub z: i32,
    /// Overrides the material's emit when 0 or more.
    pub emit: f32,
}

impl Default for SpritePiece {
    fn default() -> Self {
        Self {
            shape: "box".into(),
            at: Vec2::new(0.0, 0.0),
            to: Vec2::new(-1.0, -1.0),
            size: Vec2::new(1.0, 1.0),
            points: Vec::new(),
            material: String::new(),
            height: 1.0,
            bevel: 0.0,
            z: 0,
            emit: -1.0,
        }
    }
}

/// What one layer has in one frame. A layer with no cel in a frame is empty there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteCel {
    pub layer: i32,
    pub frame: i32,
    /// Another frame of the same layer whose cel this one shows (a linked cel); -1 when it has its own.
    pub link: i32,
    /// Pixels layer: the rectangle it covers and its palette indices, one byte each, row by row, in base64.
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub pixels: String,
    /// Pieces layer.
    pub pieces: Vec<SpritePiece>,
}

impl Default for SpriteCel {
    fn default() -> Self {
        Self { layer: 0, frame: 0, link: -1, at: [0, 0], size: [0, 0], pixels: String::new(), pieces: Vec::new() }
    }
}

impl SpriteCel {
    /// The indices of pixels (size[0] * size[1] of them; empty if they do not fit).
    pub fn indices(&self) -> Vec<u8> {
        let count = self.size[0].max(0) as usize * self.size[1].max(0) as usize;
        match decode_base64(&self.pixels) {
            Some(bytes) if bytes.len() == count => bytes,
            _ => Vec::new(),
        }
    }
    pub fn set_indices(&mut self, at: [i32; 2], size: [i32; 2], indices: &[u8]) {
        self.at = at;
        self.size = size;
        self.pixels = encode_base64(indices);
    }
}

/// An animation: frames from..to (both included) of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteTag {
    pub name: String,
    pub from: i32,
    pub to: i32,
    /// "forward", "reverse" or "pingpong".
    pub direction: String,
    #[serde(rename = "Loop")]
    pub looping: bool,
    /// Events by name, at frames counted from `from`.
    pub events: BTreeMap<String, Vec<i32>>,
}

impl Default for SpriteTag {
    fn default() -> Self {
        Self {
            name: String::new(),
            from: 0,
            to: 0,
            direction: "forward".into(),
            looping: true,
            events: BTreeMap::new(),
        }
    }
}

/// An attachment point (`Atlas::socket`): [x, y] or [x, y, degrees] in canvas pixels, per frame ("0", "1"...).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteSocket {
    pub name: String,
    pub frames: BTreeMap<String, Vec<f32>>,
}

/// A frame with every layer baked: straight-alpha RGBA rows from the top, and the normal map (xyz in RGB as
/// 128 + 127 * n, alpha: the glow), both width * height * 4 bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakedFrame {
    pub width: i32,
    pub height: i32,
    pub color: Vec<u8>,
    pub normals: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SpriteFile {
    pub format: String,
    pub version: i32,
    /// The canvas, the same for every frame.
    pub size: [i32; 2],
    /// What goes on `Sprite2D::position`, in canvas pixels.
    pub pivot: Vec2,
    /// "nearest" or "linear".
    pub filter: String,
    /// "none", "auto" (a dark line around, from the colour next to it) or a palette name.
    pub outline: String,
    /// Canvas pixels per screen pixel (art drawn at double resolution: 2).
    pub density: f32,
    pub palette: Vec<SpriteColor>,
    pub layers: Vec<SpriteLayer>,
    pub frames: Vec<SpriteFrame>,
    pub cels: Vec<SpriteCel>,
    pub tags: Vec<SpriteTag>,
    pub sockets: Vec<SpriteSocket>,
}

impl Default for SpriteFile {
    fn default() -> Self {
        Self {
            format: "bitsprite".into(),
            version: 1,
            size: [16, 16],
            pivot: Vec2::new(8.0, 16.0),
            filter: "nearest".into(),
            outline: "none".into(),
            density: 1.0,
            palette: Vec::new(),
            layers: Vec::new(),
            frames: Vec::new(),
            cels: Vec::new(),
            tags: Vec::new(),
            sockets: Vec::new(),
        }
    }
}

/// An atlas made from sprites: the text of atlas.json (the format `Atlas` reads) and its images.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackedAtlas {
    pub json: String,
    /// color = atlas.png, normals = atlas_n.png
    pub image: BakedFrame,
}

// ---------------------------------------------------------------- base64

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let v = (a << 16) | (b << 8) | c;
        out.push(ALPHABET[(v >> 18 & 63) as usize] as char);
        out.push(ALPHABET[(v >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(v >> 6 & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[(v & 63) as usize] as char } else { '=' });
    }
    out
}

/// None if it is not base64.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let text = text.as_bytes();
    if text.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for (i, quad) in text.chunks(4).enumerate() {
        let last = (i + 1) * 4 == text.len();
        let mut v = [0u32; 4];
        let mut pad = 0;
        for k in 0..4 {
            let c = quad[k];
            if c == b'=' && last && k >= 2 {
                pad += 1;
            } else {
                if pad > 0 {
                    return None;
                }
                v[k] = value(c)?;
            }
        }
        let n = v[0] << 18 | v[1] << 12 | v[2] << 6 | v[3];
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- checks

const KINDS: [&str; 3] = ["pixels", "pieces", "group"];
const SHAPES: [&str; 7] = ["box", "ellipsoid", "capsule", "polygon", "line", "pixel", "paint"];
const DIRECTIONS: [&str; 3] = ["forward", "reverse", "pingpong"];

/// false (logged) if it is not a sprite; references to things that do not exist are only warnings.
fn validate(sprite: &SpriteFile, name: &str) -> bool {
    if sprite.format != "bitsprite" {
        crate::error!("{name}: not a BitSprite sprite (Format is \"{}\")", sprite.format);
        return false;
    }
    if sprite.version > 1 {
        crate::warn!("{name}: made by a newer BitSprite (version {}); it may not look right", sprite.version);
    }
    let [sw, sh] = sprite.size;
    if sw <= 0 || sh <= 0 || sw > MAX_CANVAS || sh > MAX_CANVAS {
        crate::error!("{name}: Size must be 1..{MAX_CANVAS} on each side (it is {sw}x{sh})");
        return false;
    }
    if sprite.filter != "nearest" && sprite.filter != "linear" {
        crate::warn!("{name}: unknown Filter \"{}\" (nearest is used)", sprite.filter);
    }
    if sprite.density <= 0.0 {
        crate::warn!("{name}: Density must be more than 0 (1 is used)");
    }
    if sprite.palette.len() > 256 {
        crate::warn!("{name}: only the first 256 palette entries can be used");
    }
    let mut colors = BTreeSet::new();
    for color in &sprite.palette {
        if !colors.insert(color.name.as_str()) {
            crate::warn!("{name}: the palette has \"{}\" twice", color.name);
        }
    }
    if sprite.outline != "none" && sprite.outline != "auto" && !colors.contains(sprite.outline.as_str()) {
        crate::warn!("{name}: Outline \"{}\" is not in the palette", sprite.outline);
    }
    let layers = sprite.layers.len() as i32;
    let frames = sprite.frames.len() as i32;
    for (i, layer) in sprite.layers.iter().enumerate() {
        if !KINDS.contains(&layer.kind.as_str()) {
            crate::warn!("{name}: layer \"{}\" has an unknown Kind \"{}\"", layer.name, layer.kind);
        }
        if layer.parent >= layers
            || layer.parent == i as i32
            || (layer.parent >= 0 && sprite.layers[layer.parent as usize].kind != "group")
        {
            crate::warn!("{name}: layer \"{}\": Parent {} is not a group", layer.name, layer.parent);
        }
    }
    for frame in &sprite.frames {
        if frame.duration <= 0 {
            crate::warn!("{name}: a frame lasts {} ms (it must be more than 0)", frame.duration);
        }
    }
    let mut seen = BTreeSet::new();
    for cel in &sprite.cels {
        if cel.layer < 0 || cel.layer >= layers || cel.frame < 0 || cel.frame >= frames {
            crate::warn!("{name}: a cel is in layer {}, frame {}, which do not exist", cel.layer, cel.frame);
            continue;
        }
        if !seen.insert((cel.layer, cel.frame)) {
            crate::warn!("{name}: layer {} has two cels in frame {} (the first one is used)", cel.layer, cel.frame);
        }
        if cel.link >= 0 {
            if cel.link >= frames || cel.link == cel.frame {
                crate::warn!("{name}: layer {}, frame {}: Link {} is not another frame", cel.layer, cel.frame, cel.link);
            }
            continue;
        }
        let kind = sprite.layers[cel.layer as usize].kind.as_str();
        if kind == "pixels" && !cel.pixels.is_empty() {
            let fits = decode_base64(&cel.pixels).is_some_and(|b| {
                cel.size[0] >= 0 && cel.size[1] >= 0 && b.len() == cel.size[0] as usize * cel.size[1] as usize
            });
            if !fits {
                crate::warn!(
                    "{name}: layer {}, frame {}: Pixels is not {}x{} bytes of base64",
                    cel.layer,
                    cel.frame,
                    cel.size[0],
                    cel.size[1]
                );
            }
        }
        for piece in &cel.pieces {
            if !SHAPES.contains(&piece.shape.as_str()) {
                crate::warn!("{name}: layer {}, frame {}: unknown Shape \"{}\"", cel.layer, cel.frame, piece.shape);
            }
            if !colors.contains(piece.material.as_str()) {
                crate::warn!(
                    "{name}: layer {}, frame {}: Material \"{}\" is not in the palette",
                    cel.layer,
                    cel.frame,
                    piece.material
                );
            }
        }
        if kind != "pieces" && !cel.pieces.is_empty() {
            crate::warn!("{name}: layer {} is not a pieces layer; its pieces are ignored", cel.layer);
        }
    }
    for tag in &sprite.tags {
        if tag.name.is_empty() || tag.from < 0 || tag.to < tag.from || tag.to >= frames {
            crate::warn!("{name}: tag \"{}\" needs a name and frames From <= To inside 0..{}", tag.name, frames - 1);
        }
        if !DIRECTIONS.contains(&tag.direction.as_str()) {
            crate::warn!("{name}: tag \"{}\" has an unknown Direction \"{}\" (forward is used)", tag.name, tag.direction);
        }
    }
    true
}

// ---------------------------------------------------------------- baking

fn clamp01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

fn byte(v: f32) -> u8 {
    (clamp01(v) * 255.0).round() as u8
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let length2 = ab.x * ab.x + ab.y * ab.y;
    let t = if length2 > 0.0 { ((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / length2 } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    let d = p - (a + ab * t);
    (d.x * d.x + d.y * d.y).sqrt()
}

/// One layer of one frame while it is baked: a palette index (-1 empty), a height and a glow per pixel.
struct LayerPixels {
    width: i32,
    height: i32,
    index: Vec<i32>,
    lift: Vec<f32>,
    /// -1: the material's.
    glow: Vec<f32>,
}

impl LayerPixels {
    fn new(w: i32, h: i32) -> Self {
        let n = (w * h) as usize;
        Self { width: w, height: h, index: vec![-1; n], lift: vec![0.0; n], glow: vec![-1.0; n] }
    }
    fn set(&mut self, x: i32, y: i32, index: i32, lift: f32, glow: f32) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let i = (y * self.width + x) as usize;
        self.index[i] = index;
        self.lift[i] = lift;
        self.glow[i] = glow;
    }
}

/// Height of a piece at pixel centre `p` (None: outside it).
fn piece_height(piece: &SpritePiece, p: Vec2) -> Option<f32> {
    let height = piece.height.max(0.0);
    let bevelled = |edge: f32| if piece.bevel > 0.0 { height * (edge / piece.bevel).min(1.0) } else { height };
    let (hx, hy) = (piece.size.x * 0.5, piece.size.y * 0.5);
    let (dx, dy) = ((p.x - piece.at.x).abs(), (p.y - piece.at.y).abs());
    match piece.shape.as_str() {
        "box" => {
            if dx > hx || dy > hy {
                return None;
            }
            Some(bevelled((hx - dx).min(hy - dy) + 0.5))
        }
        "ellipsoid" => {
            if hx <= 0.0 || hy <= 0.0 {
                return None;
            }
            let r2 = (dx / hx) * (dx / hx) + (dy / hy) * (dy / hy);
            if r2 > 1.0 {
                return None;
            }
            Some(height * (1.0 - r2).sqrt())
        }
        "capsule" => {
            let radius = hx.min(hy);
            if radius <= 0.0 {
                return None;
            }
            let axis = if hx > hy { Vec2::new(hx - radius, 0.0) } else { Vec2::new(0.0, hy - radius) };
            let q = segment_distance(p, piece.at - axis, piece.at + axis) / radius;
            if q > 1.0 {
                return None;
            }
            Some(height * (1.0 - q * q).sqrt())
        }
        "polygon" => {
            let v = &piece.points;
            if v.len() < 3 {
                return None;
            }
            let mut inside = false;
            let mut edge = 1e30f32;
            let mut j = v.len() - 1;
            for i in 0..v.len() {
                if (v[i].y > p.y) != (v[j].y > p.y)
                    && p.x < (v[j].x - v[i].x) * (p.y - v[i].y) / (v[j].y - v[i].y) + v[i].x
                {
                    inside = !inside;
                }
                edge = edge.min(segment_distance(p, v[i], v[j]));
                j = i;
            }
            if !inside {
                return None;
            }
            Some(bevelled(edge + 0.5))
        }
        _ => None,
    }
}

/// Draws one piece into the layer, in the material `index`.
fn draw_piece(out: &mut LayerPixels, piece: &SpritePiece, index: i32) {
    let glow = piece.emit;
    let to = if piece.to == Vec2::new(-1.0, -1.0) { piece.at } else { piece.to };
    match piece.shape.as_str() {
        "pixel" => {
            out.set(piece.at.x.floor() as i32, piece.at.y.floor() as i32, index, piece.height.max(0.0), glow);
            return;
        }
        "paint" => {
            let (x0, x1) = (piece.at.x.min(to.x).floor() as i32, piece.at.x.max(to.x).floor() as i32);
            let (y0, y1) = (piece.at.y.min(to.y).floor() as i32, piece.at.y.max(to.y).floor() as i32);
            for y in y0.max(0)..=y1.min(out.height - 1) {
                for x in x0.max(0)..=x1.min(out.width - 1) {
                    let i = (y * out.width + x) as usize;
                    if out.index[i] < 0 {
                        continue; // paint only recolours
                    }
                    out.index[i] = index;
                    out.glow[i] = glow;
                }
            }
            return;
        }
        "line" => {
            let (a, b) = (piece.at + Vec2::new(0.5, 0.5), to + Vec2::new(0.5, 0.5));
            let half = piece.size.x.max(1.0) * 0.5;
            let (x0, x1) = ((a.x.min(b.x) - half).floor() as i32, (a.x.max(b.x) + half).ceil() as i32);
            let (y0, y1) = ((a.y.min(b.y) - half).floor() as i32, (a.y.max(b.y) + half).ceil() as i32);
            for y in y0.max(0)..=y1.min(out.height - 1) {
                for x in x0.max(0)..=x1.min(out.width - 1) {
                    if segment_distance(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), a, b) <= half + 1e-4 {
                        out.set(x, y, index, piece.height.max(0.0), glow);
                    }
                }
            }
            return;
        }
        _ => {}
    }
    // Filled shapes: test every pixel centre of the bounding box.
    let (min_x, max_x, min_y, max_y);
    if piece.shape == "polygon" {
        let Some(first) = piece.points.first() else { return };
        let (mut a, mut b, mut c, mut d) = (first.x, first.x, first.y, first.y);
        for v in &piece.points {
            a = a.min(v.x);
            b = b.max(v.x);
            c = c.min(v.y);
            d = d.max(v.y);
        }
        (min_x, max_x, min_y, max_y) = (a, b, c, d);
    } else {
        min_x = piece.at.x - piece.size.x * 0.5;
        max_x = piece.at.x + piece.size.x * 0.5;
        min_y = piece.at.y - piece.size.y * 0.5;
        max_y = piece.at.y + piece.size.y * 0.5;
    }
    for y in (min_y.floor() as i32).max(0)..=(out.height - 1).min(max_y.ceil() as i32) {
        for x in (min_x.floor() as i32).max(0)..=(out.width - 1).min(max_x.ceil() as i32) {
            if let Some(h) = piece_height(piece, Vec2::new(x as f32 + 0.5, y as f32 + 0.5)) {
                out.set(x, y, index, h, glow);
            }
        }
    }
}

/// Is the layer drawn? Not when it or a group it is in is hidden, or it is a reference.
fn shown(sprite: &SpriteFile, mut layer: i32) -> bool {
    let mut guard = 0;
    while layer >= 0 && (layer as usize) < sprite.layers.len() && guard < 64 {
        let l = &sprite.layers[layer as usize];
        if !l.visible || l.reference {
            return false;
        }
        layer = l.parent;
        guard += 1;
    }
    true
}

fn flat_normals(count: usize) -> Vec<u8> {
    let mut normals = vec![0u8; count * 4];
    for px in normals.chunks_exact_mut(4) {
        px[0] = 128;
        px[1] = 128;
        px[2] = 255;
    }
    normals
}

// ---------------------------------------------------------------- SpriteFile

impl SpriteFile {
    /// Reads a .bitsprite (relative paths: `files::asset_path`). None if it is not one (logged); what it refers
    /// to that does not exist is only a warning, and baking skips it.
    pub fn load(path: impl AsRef<Path>) -> Option<SpriteFile> {
        let path = path.as_ref();
        let full = if path.is_absolute() { path.to_path_buf() } else { crate::files::asset_path(path) };
        let Some(text) = crate::files::read(&full) else {
            crate::error!("Sprite {}: cannot read the file", path.display());
            return None;
        };
        Self::parse(&text, &path.to_string_lossy())
    }

    pub fn parse(json: &str, name: &str) -> Option<SpriteFile> {
        let sprite: SpriteFile = crate::data::from_json_named(json, name)?;
        validate(&sprite, name).then_some(sprite)
    }

    /// Writes it as JSON with a fixed key order (relative paths: `files::save_path`).
    pub fn save(&self, path: impl AsRef<Path>) -> bool {
        let path = path.as_ref();
        let full = if path.is_absolute() { path.to_path_buf() } else { crate::files::save_path(path) };
        crate::files::write(full, &self.to_json())
    }

    pub fn to_json(&self) -> String {
        crate::data::to_json(self)
    }

    /// The cel of `layer` in `frame`, following links; None if it is empty there.
    pub fn cel(&self, layer: i32, mut frame: i32) -> Option<&SpriteCel> {
        for hops in 0..2 {
            let found = self.cels.iter().find(|c| c.layer == layer && c.frame == frame)?;
            if found.link < 0 {
                return Some(found);
            }
            if found.link == frame || hops == 1 {
                return None; // only one link is followed
            }
            frame = found.link;
        }
        None
    }

    /// A palette index by name; -1 if there is none.
    pub fn color_index(&self, name: &str) -> i32 {
        self.palette.iter().take(256).position(|c| c.name == name).map_or(-1, |i| i as i32)
    }

    /// Every visible, non-reference layer of `frame`, bottom (layers[0]) to top, with the outline.
    pub fn bake(&self, frame: i32) -> BakedFrame {
        let w = self.size[0].clamp(0, MAX_CANVAS);
        let h = self.size[1].clamp(0, MAX_CANVAS);
        let count = w as usize * h as usize;
        let mut rgba = vec![0.0f32; count * 4];
        let mut normals = flat_normals(count);
        if frame < 0 || frame as usize >= self.frames.len() || count == 0 {
            return BakedFrame { width: w, height: h, color: vec![0; count * 4], normals };
        }
        let colors = self.palette.len().min(256) as i32;
        // The baked light comes from the top left; a flat surface keeps its colour exactly.
        let light = [-0.5f32, -0.5, std::f32::consts::FRAC_1_SQRT_2];

        for (l, layer) in self.layers.iter().enumerate() {
            if layer.kind == "group" || !shown(self, l as i32) {
                continue;
            }
            let Some(cel) = self.cel(l as i32, frame) else { continue };
            let mut pixels = LayerPixels::new(w, h);
            match layer.kind.as_str() {
                "pixels" => {
                    let indices = cel.indices();
                    if !indices.is_empty() {
                        for y in 0..cel.size[1] {
                            for x in 0..cel.size[0] {
                                let index = indices[(y * cel.size[0] + x) as usize] as i32;
                                if index > 0 && index < colors {
                                    pixels.set(cel.at[0] + x, cel.at[1] + y, index, layer.height, -1.0);
                                }
                            }
                        }
                    }
                }
                "pieces" => {
                    let mut order: Vec<&SpritePiece> = cel.pieces.iter().collect();
                    order.sort_by_key(|p| p.z); // stable
                    for piece in order {
                        let index = self.color_index(&piece.material);
                        if index > 0 {
                            draw_piece(&mut pixels, piece, index);
                        }
                    }
                }
                _ => continue,
            }
            // Normals from the slope of the height (outside the layer counts as 0), then shade and blend.
            let lift = |x: i32, y: i32| -> f32 {
                if x < 0 || y < 0 || x >= w || y >= h {
                    return 0.0;
                }
                let i = (y * w + x) as usize;
                if pixels.index[i] >= 0 { pixels.lift[i] } else { 0.0 }
            };
            let opacity = clamp01(layer.opacity);
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    if pixels.index[i] < 0 {
                        continue;
                    }
                    let color = &self.palette[pixels.index[i] as usize];
                    let n = [
                        -(lift(x + 1, y) - lift(x - 1, y)) * 0.5,
                        -(lift(x, y + 1) - lift(x, y - 1)) * 0.5,
                        1.0f32,
                    ];
                    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    let n = [n[0] / length, n[1] / length, n[2] / length];
                    let lit = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / light[2];
                    let shade = (0.5 + 0.5 * lit).clamp(0.5, 1.3);
                    let alpha = clamp01(color.color.a) * opacity;
                    let src = [
                        clamp01(color.color.r * shade),
                        clamp01(color.color.g * shade),
                        clamp01(color.color.b * shade),
                    ];
                    let dst = &mut rgba[i * 4..i * 4 + 4];
                    let out_alpha = alpha + dst[3] * (1.0 - alpha);
                    for c in 0..3 {
                        dst[c] = if out_alpha > 0.0 {
                            (src[c] * alpha + dst[c] * dst[3] * (1.0 - alpha)) / out_alpha
                        } else {
                            0.0
                        };
                    }
                    dst[3] = out_alpha;
                    if alpha >= 0.5 {
                        let glow = if pixels.glow[i] >= 0.0 { pixels.glow[i] } else { color.emit };
                        normals[i * 4] = byte(n[0] * 0.5 + 0.5);
                        normals[i * 4 + 1] = byte(n[1] * 0.5 + 0.5);
                        normals[i * 4 + 2] = byte(n[2] * 0.5 + 0.5);
                        normals[i * 4 + 3] = byte(glow);
                    }
                }
            }
        }

        // The outline: empty pixels next to drawn ones (up, down, left, right).
        if self.outline != "none" {
            let fixed = if self.outline == "auto" { -1 } else { self.color_index(&self.outline) };
            if self.outline == "auto" || fixed >= 0 {
                let before = rgba.clone();
                const DX: [i32; 4] = [0, 0, -1, 1];
                const DY: [i32; 4] = [-1, 1, 0, 0];
                for y in 0..h {
                    for x in 0..w {
                        let i = (y * w + x) as usize;
                        if before[i * 4 + 3] > 0.0 {
                            continue;
                        }
                        let mut darkest = None;
                        let mut darkest_luma = 2.0f32;
                        for k in 0..4 {
                            let (nx, ny) = (x + DX[k], y + DY[k]);
                            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                                continue;
                            }
                            let j = (ny * w + nx) as usize;
                            if before[j * 4 + 3] < 0.5 {
                                continue;
                            }
                            let luma = 0.299 * before[j * 4] + 0.587 * before[j * 4 + 1] + 0.114 * before[j * 4 + 2];
                            if luma < darkest_luma {
                                darkest_luma = luma;
                                darkest = Some(j);
                            }
                        }
                        let Some(j) = darkest else { continue };
                        if fixed >= 0 {
                            let c = self.palette[fixed as usize].color;
                            rgba[i * 4..i * 4 + 4].copy_from_slice(&[c.r, c.g, c.b, c.a]);
                        } else {
                            for c in 0..3 {
                                rgba[i * 4 + c] = before[j * 4 + c] * 0.35;
                            }
                            rgba[i * 4 + 3] = 1.0;
                        }
                    }
                }
            }
        }

        let color: Vec<u8> = rgba.iter().map(|&v| byte(v)).collect();
        for i in 0..count {
            if color[i * 4 + 3] == 0 {
                normals[i * 4..i * 4 + 4].copy_from_slice(&[128, 128, 255, 0]);
            }
        }
        BakedFrame { width: w, height: h, color, normals }
    }
}

// ---------------------------------------------------------------- packing

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

/// Objects with their keys sorted, as the C++ writer (nlohmann) does.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(list) => Value::Array(list.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// Bakes every frame and packs them, sorted by name, with `padding` empty pixels between them. Identical frames
/// are stored once. Names in the atlas: a sprite without tags is "<name>" (one frame) or "<name>_0".. with an
/// animation "<name>"; each tag gives "<name>_<tag>_0".. and the animation "<name>_<tag>".
pub fn pack_sprites(sprites: &[(String, SpriteFile)], padding: i32) -> PackedAtlas {
    let padding = padding.max(0);
    let mut order_by_name: Vec<&(String, SpriteFile)> = sprites.iter().collect();
    order_by_name.sort_by(|a, b| a.0.cmp(&b.0));

    // Every frame baked once; identical ones share a place.
    struct Place {
        frame: BakedFrame,
        x: i32,
        y: i32,
    }
    struct Entry<'a> {
        name: String,
        sprite: &'a SpriteFile,
        source_frame: i32,
        place: usize,
    }
    let mut places: Vec<Place> = Vec::new();
    let mut unique: HashMap<(Vec<u8>, Vec<u8>), usize> = HashMap::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut animations = Map::new();
    let mut all_linear = !order_by_name.is_empty();

    for (name, sprite) in order_by_name.iter().map(|p| (&p.0, &p.1)) {
        if sprite.filter != "linear" {
            all_linear = false;
        }
        let frames = sprite.frames.len() as i32;
        let mut place_of = vec![usize::MAX; frames.max(0) as usize];
        let mut place_for = |frame: i32| -> usize {
            if place_of[frame as usize] != usize::MAX {
                return place_of[frame as usize];
            }
            let baked = sprite.bake(frame);
            let key = (baked.color.clone(), baked.normals.clone());
            let index = *unique.entry(key).or_insert_with(|| {
                places.push(Place { frame: baked, x: 0, y: 0 });
                places.len() - 1
            });
            place_of[frame as usize] = index;
            index
        };
        // Durations in ticks of the greatest common divisor of the frames' milliseconds.
        let mut animation = |id: &str, sequence: &[i32], looping: bool, events: &BTreeMap<String, Vec<i32>>, from: i32| {
            let duration = |f: i32| sprite.frames[f as usize].duration.max(1);
            let step = sequence.iter().fold(0, |s, &f| gcd(s, duration(f))).max(1);
            let mut a = Map::new();
            a.insert("fps".into(), json!(1000.0 / step as f64));
            a.insert("loop".into(), json!(looping));
            let ticks: Vec<i32> = sequence.iter().map(|&f| duration(f) / step).collect();
            if ticks.iter().any(|&t| t != 1) {
                a.insert("durations".into(), json!(ticks));
            }
            let mut list = Map::new();
            for (event, at) in events {
                let hits: Vec<usize> = (0..sequence.len()).filter(|&k| at.contains(&(sequence[k] - from))).collect();
                if !hits.is_empty() {
                    list.insert(event.clone(), json!(hits));
                }
            }
            if !list.is_empty() {
                a.insert("events".into(), Value::Object(list));
            }
            animations.insert(id.to_string(), Value::Object(a));
        };

        if frames == 0 {
            continue;
        }
        let mut tagged = false;
        for tag in &sprite.tags {
            if tag.name.is_empty() || tag.from < 0 || tag.to < tag.from || tag.to >= frames {
                continue;
            }
            tagged = true;
            let mut sequence: Vec<i32> = Vec::new();
            if tag.direction == "reverse" {
                sequence.extend((tag.from..=tag.to).rev());
            } else {
                sequence.extend(tag.from..=tag.to);
                if tag.direction == "pingpong" {
                    sequence.extend(((tag.from + 1)..tag.to).rev());
                }
            }
            let id = format!("{name}_{}", tag.name);
            for (k, &f) in sequence.iter().enumerate() {
                entries.push(Entry { name: format!("{id}_{k}"), sprite, source_frame: f, place: place_for(f) });
            }
            animation(&id, &sequence, tag.looping, &tag.events, tag.from);
        }
        if !tagged {
            if frames == 1 {
                entries.push(Entry { name: name.clone(), sprite, source_frame: 0, place: place_for(0) });
            } else {
                let sequence: Vec<i32> = (0..frames).collect();
                for f in 0..frames {
                    entries.push(Entry { name: format!("{name}_{f}"), sprite, source_frame: f, place: place_for(f) });
                }
                animation(name, &sequence, true, &BTreeMap::new(), 0);
            }
        }
    }

    // Shelves: tallest first, then in order; the width is a power of two near the square root of the area.
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by(|&a, &b| places[b].frame.height.cmp(&places[a].frame.height));
    let mut area: i64 = 0;
    let mut widest = 1;
    for p in &places {
        area += (p.frame.width + padding) as i64 * (p.frame.height + padding) as i64;
        widest = widest.max(p.frame.width);
    }
    let mut width = 1i32;
    while width < widest || (width as i64) * (width as i64) < area {
        width *= 2;
    }
    let (mut x, mut y, mut shelf, mut height) = (0, 0, 0, 0);
    for index in order {
        let p = &mut places[index];
        if x > 0 && x + p.frame.width > width {
            x = 0;
            y += shelf + padding;
            shelf = 0;
        }
        p.x = x;
        p.y = y;
        x += p.frame.width + padding;
        shelf = shelf.max(p.frame.height);
        height = height.max(y + p.frame.height);
    }

    let image_width = if places.is_empty() { 0 } else { width };
    let pixels = image_width as usize * height as usize;
    let mut color = vec![0u8; pixels * 4];
    let mut normals = flat_normals(pixels);
    for p in &places {
        let bytes = p.frame.width as usize * 4;
        for row in 0..p.frame.height as usize {
            let from = row * bytes;
            let to = ((p.y as usize + row) * image_width as usize + p.x as usize) * 4;
            color[to..to + bytes].copy_from_slice(&p.frame.color[from..from + bytes]);
            normals[to..to + bytes].copy_from_slice(&p.frame.normals[from..from + bytes]);
        }
    }

    let mut list = Map::new();
    let mut sockets = Map::new();
    for e in &entries {
        let p = &places[e.place];
        let s = e.sprite;
        let mut rect = vec![
            json!(p.x),
            json!(p.y),
            json!(p.frame.width),
            json!(p.frame.height),
            json!(s.pivot.x as f64),
            json!(s.pivot.y as f64),
        ];
        if s.density > 0.0 && s.density != 1.0 {
            rect.push(json!(s.density as f64));
        }
        list.insert(e.name.clone(), Value::Array(rect));
        let mut points = Map::new();
        for socket in &s.sockets {
            let Some(at) = socket.frames.get(&e.source_frame.to_string()) else { continue };
            if socket.name.is_empty() || at.len() < 2 {
                continue;
            }
            let mut v = vec![json!((at[0] - s.pivot.x) as f64), json!((at[1] - s.pivot.y) as f64)];
            if at.len() > 2 {
                v.push(json!(at[2] as f64));
            }
            points.insert(socket.name.clone(), Value::Array(v));
        }
        if !points.is_empty() {
            sockets.insert(e.name.clone(), Value::Object(points));
        }
    }
    let mut root = Map::new();
    root.insert("filter".into(), json!(if all_linear { "linear" } else { "nearest" }));
    root.insert("sprites".into(), Value::Object(list));
    if !animations.is_empty() {
        root.insert("animations".into(), Value::Object(animations));
    }
    if !sockets.is_empty() {
        root.insert("sockets".into(), Value::Object(sockets));
    }
    let root = sorted(Value::Object(root));
    let mut text = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut serializer = serde_json::Serializer::with_formatter(&mut text, formatter);
    root.serialize(&mut serializer).expect("JSON in memory");
    let mut json = String::from_utf8(text).expect("UTF-8");
    json.push('\n');
    PackedAtlas { json, image: BakedFrame { width: image_width, height, color, normals } }
}
