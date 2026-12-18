//! A .bitmodel as it is written: every material, mesh, node, animation and socket by its name, with the paths
//! of the textures. It is what a model editor (BitModel) or a tool edits, saves and turns into a Model to draw.
//!     let mut file = ModelFile::load("models/robot.bitmodel").unwrap();
//!     file.meshes.insert("box".into(), modeling::cube(Vec3::splat(1.0)));
//!     file.nodes.push(Node { name: "box".into(), mesh: "box".into(), position: vec3(0.0, 0.5, 0.0), ..Default::default() });
//!     file.save("robot.bitmodel");                     // keys in a fixed order, at most 6 decimals
//!     let robot = Model::from_file(&file, Path::new(""), "robot");
//! The format is in docs/BitModel.md.

use super::{Material as LiveMaterial, Mesh as LiveMesh, ModelAnimationData, ModelData, ModelNode, ModelPart, ModelSocket, ModelTrack, Vertex3D};
use crate::colors::{self, Color};
use crate::math::{Quat, Vec2, Vec3};
use crate::render::texture::{Filter, Texture};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Multiplies the texture and the vertex colours ("Color" in the file).
    pub tint: Color,
    /// PNG relative to the .bitmodel; empty, no texture.
    pub texture: String,
    pub texture_filter: Filter,
    pub emission: f32,
    pub unlit: bool,
    /// Version 2 (Material has what each one does). The maps are PNGs next to the .bitmodel.
    pub metallic: f32,
    pub roughness: f32,
    pub normal: String,
    pub normal_scale: f32,
    pub metal_rough: String,
    pub occlusion: String,
    pub occlusion_strength: f32,
    pub emission_texture: String,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            tint: colors::WHITE,
            texture: String::new(),
            texture_filter: Filter::Nearest,
            emission: 0.0,
            unlit: false,
            metallic: 0.0,
            roughness: 1.0,
            normal: String::new(),
            normal_scale: 1.0,
            metal_rough: String::new(),
            occlusion: String::new(),
            occlusion_strength: 1.0,
            emission_texture: String::new(),
            alpha_cutoff: 0.0,
            double_sided: false,
        }
    }
}

impl Material {
    /// Uses something of version 2.
    pub fn physical(&self) -> bool {
        self.metallic != 0.0
            || self.roughness != 1.0
            || !self.normal.is_empty()
            || self.normal_scale != 1.0
            || !self.metal_rough.is_empty()
            || !self.occlusion.is_empty()
            || self.occlusion_strength != 1.0
            || !self.emission_texture.is_empty()
            || self.alpha_cutoff != 0.0
            || self.double_sided
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub material: String,
    /// Normals all zero: flat normals when it is drawn. Uvs all (0, 0) and colours all white are not written.
    pub vertices: Vec<Vertex3D>,
    /// Three per triangle, counter-clockwise seen from outside. Empty: the vertices three by three.
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Unique inside the model: animations and sockets find nodes by name.
    pub name: String,
    /// Index in nodes, before this one; -1: a root.
    pub parent: i32,
    /// Empty: it only moves its children.
    pub mesh: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Node {
    fn default() -> Self {
        Self { name: String::new(), parent: -1, mesh: String::new(), position: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::splat(1.0) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Property {
    #[default]
    Position,
    Rotation,
    Scale,
}

impl Property {
    pub fn name(self) -> &'static str {
        match self {
            Property::Position => "Position",
            Property::Rotation => "Rotation",
            Property::Scale => "Scale",
        }
    }
    /// Values per key: 4 for a rotation, 3 for the rest.
    pub fn width(self) -> usize {
        if self == Property::Rotation { 4 } else { 3 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub node: String,
    pub property: Property,
    /// "Step" in the file: holds each value until the next time. false: linear (slerp for rotations).
    pub step: bool,
    /// Seconds, growing.
    pub times: Vec<f32>,
    /// 3 per time (4 for Rotation: a quaternion X, Y, Z, W).
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// None: the last time of its tracks.
    pub duration: Option<f32>,
    pub looping: bool,
    pub tracks: Vec<Track>,
    /// Event name: the seconds where it happens.
    pub events: BTreeMap<String, Vec<f32>>,
}

impl Default for Animation {
    fn default() -> Self {
        Self { duration: None, looping: true, tracks: Vec::new(), events: BTreeMap::new() }
    }
}

impl Animation {
    /// Duration, or the last time of its tracks.
    pub fn length(&self) -> f32 {
        self.duration.unwrap_or_else(|| self.tracks.iter().filter_map(|t| t.times.last().copied()).fold(0.0, f32::max))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub node: String,
    pub position: Vec3,
    pub rotation: Quat,
}

impl Default for Socket {
    fn default() -> Self {
        Self { node: String::new(), position: Vec3::ZERO, rotation: Quat::IDENTITY }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelFile {
    pub format: String,
    pub version: i32,
    pub materials: BTreeMap<String, Material>,
    pub meshes: BTreeMap<String, Mesh>,
    /// Parents before their children.
    pub nodes: Vec<Node>,
    pub animations: BTreeMap<String, Animation>,
    pub sockets: BTreeMap<String, Socket>,
}

impl Default for ModelFile {
    fn default() -> Self {
        Self {
            format: "bitmodel".into(),
            version: 1,
            materials: BTreeMap::new(),
            meshes: BTreeMap::new(),
            nodes: Vec::new(),
            animations: BTreeMap::new(),
            sockets: BTreeMap::new(),
        }
    }
}

// ---------------------------------------------------------------- reading

struct Reader<'a> {
    name: &'a str,
}

fn number(v: &Value, fallback: f32) -> f32 {
    v.as_f64().map_or(fallback, |n| n as f32)
}

impl Reader<'_> {
    fn unknown(&self, object: &Value, known: &[&str], place: &str) {
        let Some(map) = object.as_object() else { return };
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        for key in keys {
            if !known.contains(&key.as_str()) {
                crate::warn!("{}: unknown key '{key}' in {place}", self.name);
            }
        }
    }
    fn text(&self, object: &Value, key: &str, place: &str) -> String {
        match object.get(key) {
            None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(_) => {
                crate::warn!("{}: {place}.{key} must be text", self.name);
                String::new()
            }
        }
    }
    fn boolean(&self, object: &Value, key: &str, fallback: bool, place: &str) -> bool {
        match object.get(key) {
            None => fallback,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                crate::warn!("{}: {place}.{key} must be true or false", self.name);
                fallback
            }
        }
    }
    fn numbers(&self, object: &Value, key: &str, place: &str) -> Vec<f32> {
        match object.get(key) {
            None => Vec::new(),
            Some(Value::Array(list)) => list.iter().map(|v| number(v, 0.0)).collect(),
            Some(_) => {
                crate::warn!("{}: {place}.{key} must be a list of numbers", self.name);
                Vec::new()
            }
        }
    }
    fn vector(&self, object: &Value, key: &str, fallback: Vec3) -> Vec3 {
        match object.get(key) {
            None => fallback,
            Some(Value::Array(v)) if v.len() == 3 => Vec3::new(number(&v[0], 0.0), number(&v[1], 0.0), number(&v[2], 0.0)),
            Some(_) => {
                crate::warn!("{}: {key} must be [X, Y, Z]", self.name);
                fallback
            }
        }
    }
    fn rotation(&self, object: &Value, key: &str) -> Quat {
        match object.get(key) {
            None => Quat::IDENTITY,
            Some(Value::Array(v)) if v.len() == 4 => {
                Quat::new(number(&v[0], 0.0), number(&v[1], 0.0), number(&v[2], 0.0), number(&v[3], 1.0)).normalized()
            }
            Some(_) => {
                crate::warn!("{}: {key} must be a quaternion [X, Y, Z, W]", self.name);
                Quat::IDENTITY
            }
        }
    }
    fn color(&self, object: &Value, key: &str) -> Color {
        match object.get(key) {
            None => colors::WHITE,
            Some(Value::Array(v)) if v.len() == 3 || v.len() == 4 => Color::new(
                number(&v[0], 0.0),
                number(&v[1], 0.0),
                number(&v[2], 0.0),
                if v.len() == 4 { number(&v[3], 1.0) } else { 1.0 },
            ),
            Some(_) => {
                crate::warn!("{}: {key} must be [R, G, B, A]", self.name);
                colors::WHITE
            }
        }
    }
}

fn sorted_items(v: &Value) -> Vec<(&String, &Value)> {
    let mut items: Vec<(&String, &Value)> = v.as_object().map(|m| m.iter().collect()).unwrap_or_default();
    items.sort_by(|a, b| a.0.cmp(b.0));
    items
}

impl ModelFile {
    /// Reads a .bitmodel (relative paths: files::asset_path). None if it cannot be read or it is not a
    /// bitmodel (logged). Unknown keys and values of the wrong type are warned about and skipped; names that
    /// point nowhere are kept as they are (Model::from_file warns about them, modeling::check lists them).
    pub fn load(path: impl AsRef<Path>) -> Option<ModelFile> {
        let path = path.as_ref();
        let full = if path.is_relative() { crate::files::asset_path(path) } else { path.to_path_buf() };
        let Some(text) = crate::files::read(&full) else {
            crate::error!("Cannot read the model {}", full.display());
            return None;
        };
        Self::parse(&text, &path.to_string_lossy())
    }

    pub fn parse(text: &str, name: &str) -> Option<ModelFile> {
        let json: Value = match serde_json::from_str(text) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                crate::error!("{name}: not valid JSON");
                return None;
            }
        };
        if json.get("Format").and_then(Value::as_str) != Some("bitmodel") {
            crate::error!("{name}: \"Format\" must be \"bitmodel\"");
            return None;
        }
        let r = Reader { name };
        r.unknown(&json, &["Format", "Version", "Materials", "Meshes", "Nodes", "Animations", "Sockets"], "the model");
        let mut file = ModelFile::default();
        if let Some(v) = json.get("Version").filter(|v| v.is_number()) {
            file.version = number(v, 1.0) as i32;
            if file.version > 2 {
                crate::warn!("{name}: version {} is newer than this BitMotor reads (2)", file.version);
            }
        }

        if let Some(materials) = json.get("Materials").filter(|v| v.is_object()) {
            for (key, m) in sorted_items(materials) {
                let place = format!("material {key}");
                r.unknown(
                    m,
                    &[
                        "Color", "Texture", "Filter", "Emission", "Unlit", "Metallic", "Roughness", "Normal", "NormalScale",
                        "MetalRough", "Occlusion", "OcclusionStrength", "EmissionTexture", "AlphaCutoff", "DoubleSided",
                    ],
                    &place,
                );
                let filter = r.text(m, "Filter", &place);
                if !filter.is_empty() && filter != "nearest" && filter != "linear" {
                    crate::warn!("{name}: {place}: Filter must be nearest or linear, not '{filter}'");
                }
                let num = |key: &str, fallback: f32| m.get(key).map_or(fallback, |v| number(v, fallback));
                let material = Material {
                    tint: r.color(m, "Color"),
                    texture: r.text(m, "Texture", &place),
                    texture_filter: if filter == "linear" { Filter::Linear } else { Filter::Nearest },
                    emission: m.get("Emission").map_or(0.0, |v| number(v, 0.0)),
                    unlit: r.boolean(m, "Unlit", false, &place),
                    metallic: num("Metallic", 0.0).clamp(0.0, 1.0),
                    roughness: num("Roughness", 1.0).clamp(0.0, 1.0),
                    normal: r.text(m, "Normal", &place),
                    normal_scale: num("NormalScale", 1.0),
                    metal_rough: r.text(m, "MetalRough", &place),
                    occlusion: r.text(m, "Occlusion", &place),
                    occlusion_strength: num("OcclusionStrength", 1.0).clamp(0.0, 1.0),
                    emission_texture: r.text(m, "EmissionTexture", &place),
                    alpha_cutoff: num("AlphaCutoff", 0.0).clamp(0.0, 1.0),
                    double_sided: r.boolean(m, "DoubleSided", false, &place),
                };
                file.materials.insert(key.clone(), material);
            }
        }

        if let Some(meshes) = json.get("Meshes").filter(|v| v.is_object()) {
            for (key, m) in sorted_items(meshes) {
                let place = format!("mesh {key}");
                r.unknown(m, &["Material", "Positions", "Normals", "Uvs", "Colors", "Indices"], &place);
                let positions = r.numbers(m, "Positions", &place);
                let normals = r.numbers(m, "Normals", &place);
                let uvs = r.numbers(m, "Uvs", &place);
                let colors_list = r.numbers(m, "Colors", &place);
                let count = positions.len() / 3;
                if positions.len() % 3 != 0 || count == 0 {
                    crate::warn!("{name}: {place} needs Positions, three numbers per vertex");
                    continue;
                }
                let has_normals = normals.len() == count * 3;
                let has_uvs = uvs.len() == count * 2;
                let has_colors = colors_list.len() == count * 4;
                if !normals.is_empty() && !has_normals {
                    crate::warn!("{name}: {place}: Normals do not match the vertices");
                }
                if !uvs.is_empty() && !has_uvs {
                    crate::warn!("{name}: {place}: Uvs do not match the vertices");
                }
                if !colors_list.is_empty() && !has_colors {
                    crate::warn!("{name}: {place}: Colors do not match the vertices");
                }
                let mut mesh = Mesh { material: r.text(m, "Material", &place), ..Default::default() };
                for i in 0..count {
                    let mut v = Vertex3D { position: Vec3::new(positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]), ..Default::default() };
                    if has_normals {
                        v.normal = Vec3::new(normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]);
                    }
                    if has_uvs {
                        v.uv = Vec2::new(uvs[i * 2], uvs[i * 2 + 1]);
                    }
                    if has_colors {
                        v.tint = Color::new(colors_list[i * 4], colors_list[i * 4 + 1], colors_list[i * 4 + 2], colors_list[i * 4 + 3]);
                    }
                    mesh.vertices.push(v);
                }
                if let Some(Value::Array(list)) = m.get("Indices") {
                    for i in list {
                        match i.as_u64() {
                            Some(n) if i.is_u64() => mesh.indices.push(n as u32),
                            _ => crate::warn!("{name}: {place}: Indices must be whole numbers from 0"),
                        }
                    }
                }
                file.meshes.insert(key.clone(), mesh);
            }
        }

        if let Some(Value::Array(nodes)) = json.get("Nodes") {
            for n in nodes {
                r.unknown(n, &["Name", "Parent", "Mesh", "Position", "Rotation", "Scale"], "a node");
                let mut node = Node { name: r.text(n, "Name", "a node"), ..Default::default() };
                node.parent = n.get("Parent").and_then(Value::as_i64).map_or(-1, |p| p as i32);
                if node.parent >= file.nodes.len() as i32 || node.parent < -1 {
                    crate::warn!("{name}: node '{}' has a parent that comes after it (ignored)", node.name);
                    node.parent = -1;
                }
                node.mesh = r.text(n, "Mesh", &format!("node {}", node.name));
                node.position = r.vector(n, "Position", Vec3::ZERO);
                node.rotation = r.rotation(n, "Rotation");
                node.scale = r.vector(n, "Scale", Vec3::splat(1.0));
                file.nodes.push(node);
            }
        }

        if let Some(animations) = json.get("Animations").filter(|v| v.is_object()) {
            for (key, a) in sorted_items(animations) {
                let place = format!("animation {key}");
                r.unknown(a, &["Duration", "Loop", "Tracks", "Events"], &place);
                let mut animation = Animation { looping: r.boolean(a, "Loop", true, &place), ..Default::default() };
                if let Some(d) = a.get("Duration").filter(|v| v.is_number()) {
                    animation.duration = Some(number(d, 0.0));
                }
                if let Some(Value::Array(tracks)) = a.get("Tracks") {
                    for t in tracks {
                        r.unknown(t, &["Node", "Property", "Interpolation", "Times", "Values"], &place);
                        let node = r.text(t, "Node", &place);
                        let property = match r.text(t, "Property", &place).as_str() {
                            "Position" => Property::Position,
                            "Rotation" => Property::Rotation,
                            "Scale" => Property::Scale,
                            other => {
                                crate::warn!("{name}: {place}: Property must be Position, Rotation or Scale, not '{other}'");
                                continue;
                            }
                        };
                        let interpolation = r.text(t, "Interpolation", &place);
                        if !interpolation.is_empty() && interpolation != "Linear" && interpolation != "Step" {
                            crate::warn!("{name}: {place}: Interpolation must be Linear or Step, not '{interpolation}'");
                        }
                        let times = r.numbers(t, "Times", &place);
                        if times.windows(2).any(|w| w[1] < w[0]) {
                            crate::warn!("{name}: {place}: Times must grow");
                        }
                        let values = r.numbers(t, "Values", &place);
                        animation.tracks.push(Track { node, property, step: interpolation == "Step", times, values });
                    }
                }
                if let Some(events) = a.get("Events").filter(|v| v.is_object()) {
                    for (event, times) in sorted_items(events) {
                        let list = animation.events.entry(event.clone()).or_default();
                        if let Value::Array(times) = times {
                            list.extend(times.iter().filter_map(|t| t.as_f64().map(|t| t as f32)));
                        }
                    }
                }
                file.animations.insert(key.clone(), animation);
            }
        }

        if let Some(sockets) = json.get("Sockets").filter(|v| v.is_object()) {
            for (key, s) in sorted_items(sockets) {
                let place = format!("socket {key}");
                r.unknown(s, &["Node", "Position", "Rotation"], &place);
                file.sockets.insert(
                    key.clone(),
                    Socket { node: r.text(s, "Node", &place), position: r.vector(s, "Position", Vec3::ZERO), rotation: r.rotation(s, "Rotation") },
                );
            }
        }
        Some(file)
    }

    /// The index of the node with that name in nodes, or -1.
    pub fn find_node(&self, name: &str) -> i32 {
        self.nodes.iter().position(|n| n.name == name).map_or(-1, |i| i as i32)
    }

    /// Writes to_json (relative paths: files::save_path).
    pub fn save(&self, path: impl AsRef<Path>) -> bool {
        let path = path.as_ref();
        let full = if path.is_absolute() { path.to_path_buf() } else { crate::files::save_path(path) };
        crate::files::write(full, &self.to_json())
    }

    /// The JSON text: keys in the order of docs/BitModel.md, names sorted, numbers with at most 6 decimals,
    /// one vertex (or triangle) per line. The same model always gives the same bytes.
    pub fn to_json(&self) -> String {
        // Version 2 as soon as something needs it, so version 1 readers never get keys they do not know.
        let mut version = self.version;
        if self.materials.values().any(Material::physical) {
            version = version.max(2);
        }
        let mut out = format!("{{\n  \"Format\": {},\n  \"Version\": {version}", quoted(&self.format));
        let section = |out: &mut String, key: &str| {
            out.push_str(",\n  ");
            out.push_str(&quoted(key));
            out.push_str(": ");
        };

        if !self.materials.is_empty() {
            section(&mut out, "Materials");
            out.push_str("{\n");
            for (i, (key, m)) in self.materials.iter().enumerate() {
                let mut line = Line::default();
                if m.tint != colors::WHITE {
                    line.add("Color", list(&[m.tint.r, m.tint.g, m.tint.b, m.tint.a]));
                }
                if !m.texture.is_empty() {
                    line.add("Texture", quoted(&m.texture));
                }
                if m.texture_filter == Filter::Linear {
                    line.add("Filter", "\"linear\"".into());
                }
                if m.emission != 0.0 {
                    line.add("Emission", number_text(m.emission));
                }
                if m.unlit {
                    line.add("Unlit", "true".into());
                }
                if m.metallic != 0.0 {
                    line.add("Metallic", number_text(m.metallic));
                }
                if m.roughness != 1.0 {
                    line.add("Roughness", number_text(m.roughness));
                }
                if !m.normal.is_empty() {
                    line.add("Normal", quoted(&m.normal));
                }
                if m.normal_scale != 1.0 {
                    line.add("NormalScale", number_text(m.normal_scale));
                }
                if !m.metal_rough.is_empty() {
                    line.add("MetalRough", quoted(&m.metal_rough));
                }
                if !m.occlusion.is_empty() {
                    line.add("Occlusion", quoted(&m.occlusion));
                }
                if m.occlusion_strength != 1.0 {
                    line.add("OcclusionStrength", number_text(m.occlusion_strength));
                }
                if !m.emission_texture.is_empty() {
                    line.add("EmissionTexture", quoted(&m.emission_texture));
                }
                if m.alpha_cutoff != 0.0 {
                    line.add("AlphaCutoff", number_text(m.alpha_cutoff));
                }
                if m.double_sided {
                    line.add("DoubleSided", "true".into());
                }
                out.push_str(&format!("    {}: {}{}", quoted(key), line.done(), if i + 1 < self.materials.len() { ",\n" } else { "\n" }));
            }
            out.push_str("  }");
        }

        if !self.meshes.is_empty() {
            section(&mut out, "Meshes");
            out.push_str("{\n");
            for (i, (key, m)) in self.meshes.iter().enumerate() {
                let mut parts = Vec::new();
                if !m.material.is_empty() {
                    parts.push(format!("\"Material\": {}", quoted(&m.material)));
                }
                let (mut positions, mut normals, mut uvs, mut cols) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let (mut any_normal, mut any_uv, mut any_color) = (false, false, false);
                for v in &m.vertices {
                    positions.extend([v.position.x, v.position.y, v.position.z]);
                    normals.extend([v.normal.x, v.normal.y, v.normal.z]);
                    uvs.extend([v.uv.x, v.uv.y]);
                    cols.extend([v.tint.r, v.tint.g, v.tint.b, v.tint.a]);
                    any_normal |= v.normal != Vec3::ZERO;
                    any_uv |= v.uv != Vec2::ZERO;
                    any_color |= v.tint != colors::WHITE;
                }
                let indent = "      ";
                let floats = |values: &[f32], width: usize| block(&values.iter().map(|&v| number_text(v)).collect::<Vec<_>>(), width, indent);
                parts.push(format!("\"Positions\": {}", floats(&positions, 3)));
                if any_normal {
                    parts.push(format!("\"Normals\": {}", floats(&normals, 3)));
                }
                if any_uv {
                    parts.push(format!("\"Uvs\": {}", floats(&uvs, 2)));
                }
                if any_color {
                    parts.push(format!("\"Colors\": {}", floats(&cols, 4)));
                }
                if !m.indices.is_empty() {
                    parts.push(format!("\"Indices\": {}", block(&m.indices.iter().map(u32::to_string).collect::<Vec<_>>(), 3, indent)));
                }
                out.push_str(&format!("    {}: {{\n", quoted(key)));
                for (k, p) in parts.iter().enumerate() {
                    out.push_str(&format!("{indent}{p}{}", if k + 1 < parts.len() { ",\n" } else { "\n" }));
                }
                out.push_str(if i + 1 < self.meshes.len() { "    },\n" } else { "    }\n" });
            }
            out.push_str("  }");
        }

        if !self.nodes.is_empty() {
            section(&mut out, "Nodes");
            out.push_str("[\n");
            for (i, n) in self.nodes.iter().enumerate() {
                let mut line = Line::default();
                line.add("Name", quoted(&n.name));
                line.add("Parent", n.parent.to_string());
                if !n.mesh.is_empty() {
                    line.add("Mesh", quoted(&n.mesh));
                }
                if n.position != Vec3::ZERO {
                    line.add("Position", vector(n.position));
                }
                if n.rotation != Quat::IDENTITY {
                    line.add("Rotation", rotation(n.rotation));
                }
                if n.scale != Vec3::splat(1.0) {
                    line.add("Scale", vector(n.scale));
                }
                out.push_str(&format!("    {}{}", line.done(), if i + 1 < self.nodes.len() { ",\n" } else { "\n" }));
            }
            out.push_str("  ]");
        }

        if !self.animations.is_empty() {
            section(&mut out, "Animations");
            out.push_str("{\n");
            for (i, (key, a)) in self.animations.iter().enumerate() {
                let mut parts = Vec::new();
                if let Some(d) = a.duration {
                    parts.push(format!("\"Duration\": {}", number_text(d)));
                }
                if !a.looping {
                    parts.push("\"Loop\": false".to_string());
                }
                if !a.tracks.is_empty() {
                    let mut tracks = String::from("\"Tracks\": [\n");
                    for (t, track) in a.tracks.iter().enumerate() {
                        let mut line = Line::default();
                        line.add("Node", quoted(&track.node));
                        line.add("Property", quoted(track.property.name()));
                        if track.step {
                            line.add("Interpolation", "\"Step\"".into());
                        }
                        line.add("Times", list(&track.times));
                        line.add("Values", list(&track.values));
                        tracks.push_str(&format!("        {}{}", line.done(), if t + 1 < a.tracks.len() { ",\n" } else { "\n" }));
                    }
                    parts.push(tracks + "      ]");
                }
                if !a.events.is_empty() {
                    let mut line = Line::default();
                    for (event, times) in &a.events {
                        line.add(event, list(times));
                    }
                    parts.push(format!("\"Events\": {}", line.done()));
                }
                out.push_str(&format!("    {}: {{\n", quoted(key)));
                for (k, p) in parts.iter().enumerate() {
                    out.push_str(&format!("      {p}{}", if k + 1 < parts.len() { ",\n" } else { "\n" }));
                }
                out.push_str(if i + 1 < self.animations.len() { "    },\n" } else { "    }\n" });
            }
            out.push_str("  }");
        }

        if !self.sockets.is_empty() {
            section(&mut out, "Sockets");
            out.push_str("{\n");
            for (i, (key, s)) in self.sockets.iter().enumerate() {
                let mut line = Line::default();
                line.add("Node", quoted(&s.node));
                if s.position != Vec3::ZERO {
                    line.add("Position", vector(s.position));
                }
                if s.rotation != Quat::IDENTITY {
                    line.add("Rotation", rotation(s.rotation));
                }
                out.push_str(&format!("    {}: {}{}", quoted(key), line.done(), if i + 1 < self.sockets.len() { ",\n" } else { "\n" }));
            }
            out.push_str("  }");
        }
        out + "\n}\n"
    }
}

// ---------------------------------------------------------------- writing helpers

/// At most 6 decimals, no trailing zeros, never "-0": the same float always gives the same text.
pub fn number_text(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    let mut text = format!("{:.6}", value as f64);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".into();
    }
    text
}

pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list(values: &[f32]) -> String {
    format!("[{}]", values.iter().map(|&v| number_text(v)).collect::<Vec<_>>().join(", "))
}

fn vector(v: Vec3) -> String {
    list(&[v.x, v.y, v.z])
}

fn rotation(q: Quat) -> String {
    list(&[q.x, q.y, q.z, q.w])
}

/// `"Key": value` pairs joined on one line: {"A": 1, "B": 2}.
#[derive(Default)]
struct Line {
    text: String,
}

impl Line {
    fn add(&mut self, key: &str, value: String) {
        self.text.push_str(if self.text.is_empty() { "{" } else { ", " });
        self.text.push_str(&quoted(key));
        self.text.push_str(": ");
        self.text.push_str(&value);
    }
    fn done(&self) -> String {
        if self.text.is_empty() { "{}".into() } else { format!("{}}}", self.text) }
    }
}

/// A long list of values, `width` per line.
fn block(values: &[String], width: usize, indent: &str) -> String {
    let mut out = String::from("[\n");
    let mut i = 0;
    while i < values.len() {
        out.push_str(indent);
        out.push_str("  ");
        out.push_str(&values[i..(i + width).min(values.len())].join(", "));
        out.push_str(if i + width < values.len() { ",\n" } else { "\n" });
        i += width;
    }
    out + indent + "]"
}

// ---------------------------------------------------------------- to a Model

/// A ModelFile ready to draw: names resolved (what points nowhere is warned about and left out), rotations
/// normalised and the textures loaded. Not `full`: only the nodes, animations and sockets, and quiet (for poses).
pub(crate) fn build_model(file: &ModelFile, folder: &Path, name: &str, full: bool) -> ModelData {
    let mut data = ModelData::default();
    let warn = |text: String| {
        if full {
            crate::warn!("{text}");
        }
    };

    let mut materials: BTreeMap<&str, LiveMaterial> = BTreeMap::new();
    for (key, m) in &file.materials {
        let load = |path: &str| {
            if !full || path.is_empty() {
                return Texture::NONE;
            }
            let p = folder.join(path);
            Texture::load(if p.is_relative() { crate::files::asset_path(&p) } else { p }, m.texture_filter)
        };
        materials.insert(
            key,
            LiveMaterial {
                tint: m.tint,
                image: load(&m.texture),
                emission: m.emission,
                unlit: m.unlit,
                metallic: m.metallic,
                roughness: m.roughness,
                normal_map: load(&m.normal),
                normal_scale: m.normal_scale,
                metal_rough_map: load(&m.metal_rough),
                occlusion_map: load(&m.occlusion),
                occlusion_strength: m.occlusion_strength,
                emission_map: load(&m.emission_texture),
                alpha_cutoff: m.alpha_cutoff,
                double_sided: m.double_sided,
            },
        );
    }

    let mut mesh_index: BTreeMap<&str, i32> = BTreeMap::new();
    for (key, m) in &file.meshes {
        if !full || m.vertices.is_empty() {
            continue;
        }
        let look = match materials.get(m.material.as_str()) {
            Some(found) => found.clone(),
            None => {
                if !m.material.is_empty() {
                    warn(format!("{name}: mesh {key} uses the material '{}', which does not exist", m.material));
                }
                LiveMaterial::default()
            }
        };
        mesh_index.insert(key, data.meshes.len() as i32);
        data.meshes.push(ModelPart { geometry: LiveMesh::new(m.vertices.clone(), m.indices.clone()), look });
    }

    let mut node_index: BTreeMap<&str, i32> = BTreeMap::new();
    for n in &file.nodes {
        let parent = if n.parent >= 0 && (n.parent as usize) < data.nodes.len() { n.parent } else { -1 };
        if n.parent != parent {
            warn(format!("{name}: node '{}' has a parent that comes after it (ignored)", n.name));
        }
        let mut mesh = -1;
        if !n.mesh.is_empty() {
            match mesh_index.get(n.mesh.as_str()) {
                Some(&i) => mesh = i,
                None => {
                    if full {
                        warn(format!("{name}: node '{}' uses the mesh '{}', which does not exist", n.name, n.mesh));
                    }
                }
            }
        }
        if !n.name.is_empty() {
            node_index.insert(&n.name, data.nodes.len() as i32);
        }
        data.nodes.push(ModelNode { name: n.name.clone(), parent, mesh, position: n.position, rotation: n.rotation.normalized(), scale: n.scale });
    }
    // A file with meshes and no nodes shows every mesh at the origin.
    if data.nodes.is_empty() {
        for i in 0..data.meshes.len() {
            data.nodes.push(ModelNode { parent: -1, mesh: i as i32, scale: Vec3::splat(1.0), ..Default::default() });
        }
    }

    let node_named = |n: &str, place: &str| -> i32 {
        match node_index.get(n) {
            Some(&i) => i,
            None => {
                warn(format!("{name}: {place} names the node '{n}', which does not exist"));
                -1
            }
        }
    };

    for (key, a) in &file.animations {
        let place = format!("animation {key}");
        let mut animation = ModelAnimationData { looping: a.looping, ..Default::default() };
        for t in &a.tracks {
            let node = node_named(&t.node, &place);
            let width = t.property.width();
            if node < 0 || t.times.is_empty() || t.values.len() != t.times.len() * width {
                if node >= 0 {
                    warn(format!("{name}: {place}: a track needs {width} Values per time"));
                }
                continue;
            }
            let mut values = t.values.clone();
            if t.property == Property::Rotation {
                for q in values.chunks_exact_mut(4) {
                    let n = Quat::new(q[0], q[1], q[2], q[3]).normalized();
                    q.copy_from_slice(&[n.x, n.y, n.z, n.w]);
                }
            }
            animation.tracks.push(ModelTrack { node, property: t.property, step: t.step, times: t.times.clone(), values });
        }
        let last = animation.tracks.iter().map(|t| *t.times.last().unwrap()).fold(0.0, f32::max);
        animation.duration = a.duration.unwrap_or(last);
        for (event, times) in &a.events {
            for &time in times {
                animation.events.push((event.clone(), time));
            }
        }
        data.animations.insert(key.clone(), animation);
    }

    for (key, s) in &file.sockets {
        let node = node_named(&s.node, &format!("socket {key}"));
        if node < 0 {
            continue;
        }
        data.sockets.insert(key.clone(), ModelSocket { node, position: s.position, rotation: s.rotation.normalized() });
    }
    data
}

#[allow(dead_code)]
fn unused(_: Map<String, Value>) {}
