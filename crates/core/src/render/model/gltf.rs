//! glTF 2.0 (.glb and .gltf) to and from ModelFile.
//!
//! Reading never panics on a broken file: a value of the wrong type or an index out of range is
//! treated as missing (the C++ version aborted on some of them).

use super::file::{Animation, Material, Mesh, ModelFile, Node, Property, Socket, Track};
use super::modeling::{flat_normals, index};
use crate::colors;
use crate::math::{Quat, Vec2, Vec3};
use crate::render::texture::Filter;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// An image that was inside the glTF (embedded or in the .glb), to be saved next to the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GltfImage {
    /// The file name the materials use for it.
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What `import_gltf` read.
#[derive(Clone, Debug, Default)]
pub struct GltfImport {
    pub file: ModelFile,
    pub images: Vec<GltfImage>,
    /// What was left out or changed, sorted, without repeats.
    pub notes: Vec<String>,
}

const GLB_MAGIC: u32 = 0x4654_6C67;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;
static NULL: Value = Value::Null;

fn read_u32(p: &[u8]) -> u32 {
    u32::from_le_bytes([p[0], p[1], p[2], p[3]])
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// glTF colours are linear; BitMotor's are sRGB.
fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        })
    };
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0);
    for c in text.bytes() {
        if matches!(c, b'=' | b'\n' | b'\r' | b' ') {
            continue;
        }
        buffer = (buffer << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits & 0xFF) as u8);
        }
    }
    Some(out)
}

// ---- safe JSON access

fn at<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&NULL)
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a.as_slice())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn index_of(v: &Value) -> Option<usize> {
    v.as_u64().map(|n| n as usize)
}

fn float(v: &Value, fallback: f32) -> f32 {
    v.as_f64().map_or(fallback, |f| f as f32)
}

fn floats_of(v: &Value, count: usize) -> Option<Vec<f32>> {
    let a = v.as_array()?;
    if a.len() != count {
        return None;
    }
    a.iter().map(|x| x.as_f64().map(|f| f as f32)).collect()
}

fn vec3_of(v: &Value, fallback: Vec3) -> Vec3 {
    floats_of(v, 3).map_or(fallback, |f| Vec3::new(f[0], f[1], f[2]))
}

fn quat_of(v: &Value) -> Option<Quat> {
    floats_of(v, 4).map(|q| Quat::new(q[0], q[1], q[2], q[3]).normalized())
}

fn components_of(kind: &str) -> usize {
    match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        _ => 0,
    }
}

struct Reader<'a> {
    root: &'a Value,
    buffers: Vec<Vec<u8>>,
    notes: Vec<String>,
}

impl Reader<'_> {
    /// An accessor's values as floats (normalised integers to 0..1) and their components per element.
    fn floats(&mut self, index: Option<usize>) -> (Vec<f32>, usize) {
        let Some(a) = index.and_then(|i| self.root.get("accessors")?.get(i)) else { return (Vec::new(), 0) };
        let components = components_of(a.get("type").and_then(Value::as_str).unwrap_or(""));
        let count = index_of(at(a, "count")).unwrap_or(0);
        // A count far past what any buffer could hold is broken: do not allocate it.
        let largest = self.buffers.iter().map(Vec::len).max().unwrap_or(0);
        if count > largest.max(1) * 4 && a.get("bufferView").is_some() {
            return (Vec::new(), components);
        }
        if a.get("sparse").is_some() {
            self.notes.push("sparse accessors are read without their sparse values".into());
        }
        let view = index_of(at(a, "bufferView")).and_then(|v| self.root.get("bufferViews")?.get(v));
        let Some(view) = view.filter(|_| components > 0) else {
            if count > 1 << 24 {
                return (Vec::new(), components);
            }
            return (vec![0.0; count * components], components);
        };
        let Some(data) = self.buffers.get(index_of(at(view, "buffer")).unwrap_or(0)) else {
            return (Vec::new(), components);
        };
        let kind = at(a, "componentType").as_u64().unwrap_or(5126);
        let normalized = at(a, "normalized").as_bool().unwrap_or(false);
        let size = match kind {
            5126 | 5125 => 4,
            5122 | 5123 => 2,
            _ => 1,
        };
        let stride = index_of(at(view, "byteStride")).unwrap_or(size * components);
        let start = index_of(at(view, "byteOffset")).unwrap_or(0) + index_of(at(a, "byteOffset")).unwrap_or(0);
        let mut out = vec![0.0f32; count * components];
        for i in 0..count {
            for k in 0..components {
                let pos = start + i * stride + k * size;
                let Some(p) = data.get(pos..pos + size) else { return (Vec::new(), components) };
                out[i * components + k] = match kind {
                    5126 => f32::from_bits(read_u32(p)),
                    5125 => read_u32(p) as f32,
                    5123 => {
                        let u = u16::from_le_bytes([p[0], p[1]]) as f32;
                        if normalized { u / 65535.0 } else { u }
                    }
                    5122 => {
                        let s = i16::from_le_bytes([p[0], p[1]]) as f32;
                        if normalized { (s / 32767.0).max(-1.0) } else { s }
                    }
                    5121 => {
                        if normalized { p[0] as f32 / 255.0 } else { p[0] as f32 }
                    }
                    5120 => {
                        let s = p[0] as i8 as f32;
                        if normalized { (s / 127.0).max(-1.0) } else { s }
                    }
                    _ => return (Vec::new(), components),
                };
            }
        }
        (out, components)
    }

    fn indices(&mut self, index: Option<usize>) -> Vec<u32> {
        self.floats(index).0.into_iter().map(|v| v.max(0.0) as u32).collect()
    }

    /// A bufferView's bytes (for images).
    fn view(&self, index: usize) -> Vec<u8> {
        let Some(view) = self.root.get("bufferViews").and_then(|v| v.get(index)) else { return Vec::new() };
        let Some(buffer) = self.buffers.get(index_of(at(view, "buffer")).unwrap_or(0)) else { return Vec::new() };
        let start = index_of(at(view, "byteOffset")).unwrap_or(0);
        let length = index_of(at(view, "byteLength")).unwrap_or(0);
        start.checked_add(length).and_then(|end| buffer.get(start..end)).map_or(Vec::new(), <[u8]>::to_vec)
    }
}

/// Position, rotation and scale of a matrix without shear.
fn decompose(a: &[f32]) -> (Vec3, Quat, Vec3) {
    let position = Vec3::new(a[12], a[13], a[14]);
    let (mut x, mut y, mut z) = (Vec3::new(a[0], a[1], a[2]), Vec3::new(a[4], a[5], a[6]), Vec3::new(a[8], a[9], a[10]));
    let mut scale = Vec3::new(x.length(), y.length(), z.length());
    if x.cross(y).dot(z) < 0.0 {
        scale.x = -scale.x;
    }
    if scale.x != 0.0 {
        x = x / scale.x;
    }
    if scale.y != 0.0 {
        y = y / scale.y;
    }
    if scale.z != 0.0 {
        z = z / scale.z;
    }
    let trace = x.x + y.y + z.z;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        Quat::new((y.z - z.y) / s, (z.x - x.z) / s, (x.y - y.x) / s, s / 4.0)
    } else if x.x > y.y && x.x > z.z {
        let s = (1.0 + x.x - y.y - z.z).sqrt() * 2.0;
        Quat::new(s / 4.0, (y.x + x.y) / s, (z.x + x.z) / s, (y.z - z.y) / s)
    } else if y.y > z.z {
        let s = (1.0 + y.y - x.x - z.z).sqrt() * 2.0;
        Quat::new((y.x + x.y) / s, s / 4.0, (z.y + y.z) / s, (z.x - x.z) / s)
    } else {
        let s = (1.0 + z.z - x.x - y.y).sqrt() * 2.0;
        Quat::new((z.x + x.z) / s, (z.y + y.z) / s, s / 4.0, (x.y - y.x) / s)
    };
    (position, q.normalized(), scale)
}

fn unique_in(taken: &mut BTreeSet<String>, base: String) -> String {
    let base = if base.is_empty() { "part".to_string() } else { base };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}{n}");
        n += 1;
    }
    taken.insert(name.clone());
    name
}

/// Reads a .glb or .gltf. `files` gives the bytes of the buffers a .gltf names by path (None: missing).
/// Images come back in `images` (embedded) or by their path in the materials. Skins, cameras and morph
/// targets are left out and noted. Sockets and events come back from files that export_glb wrote.
pub fn import_gltf(bytes: &[u8], files: &dyn Fn(&str) -> Option<Vec<u8>>, name: &str) -> Option<GltfImport> {
    let mut json_text: &[u8] = bytes;
    let mut bin = Vec::new();
    let mut glb = false;
    if bytes.len() >= 12 && read_u32(bytes) == GLB_MAGIC {
        glb = true;
        json_text = &[];
        let mut pos = 12usize;
        while pos + 8 <= bytes.len() {
            let length = read_u32(&bytes[pos..]) as usize;
            let kind = read_u32(&bytes[pos + 4..]);
            pos += 8;
            if pos + length > bytes.len() {
                break;
            }
            if kind == JSON_CHUNK {
                json_text = &bytes[pos..pos + length];
            }
            if kind == BIN_CHUNK {
                bin = bytes[pos..pos + length].to_vec();
            }
            pos += length.div_ceil(4) * 4;
        }
    }
    let root: Value = match serde_json::from_slice(json_text) {
        Ok(v @ Value::Object(_)) if v.get("asset").is_some() => v,
        _ => {
            crate::error!("{name}: not a glTF file");
            return None;
        }
    };
    if !text(at(&root, "asset"), "version").unwrap_or_default().starts_with('2') {
        crate::error!("{name}: only glTF 2.0 can be read");
        return None;
    }

    let mut file = ModelFile::default();
    let mut images = Vec::new();
    let mut r = Reader { root: &root, buffers: Vec::new(), notes: Vec::new() };

    for (i, b) in items(at(&root, "buffers")).iter().enumerate() {
        let uri = text(b, "uri").unwrap_or_default();
        if uri.is_empty() {
            r.buffers.push(if glb && i == 0 { bin.clone() } else { Vec::new() });
        } else if uri.starts_with("data:") {
            r.buffers.push(uri.find(',').and_then(|c| base64(&uri[c + 1..])).unwrap_or_default());
        } else {
            let Some(data) = files(&uri) else {
                crate::error!("{name}: cannot read the buffer {uri}");
                return None;
            };
            r.buffers.push(data);
        }
    }

    // ---- images and materials
    let mut image_names = Vec::new();
    for (i, image) in items(at(&root, "images")).iter().enumerate() {
        let uri = text(image, "uri").unwrap_or_default();
        let mime = text(image, "mimeType").unwrap_or_default();
        let jpeg = mime == "image/jpeg" || uri.ends_with(".jpg") || uri.ends_with(".jpeg") || uri.starts_with("data:image/jpeg");
        if !uri.is_empty() && !uri.starts_with("data:") {
            image_names.push(uri);
            continue;
        }
        let data = if !uri.is_empty() {
            uri.find(',').and_then(|c| base64(&uri[c + 1..])).unwrap_or_default()
        } else if let Some(view) = index_of(at(image, "bufferView")) {
            r.view(view)
        } else {
            Vec::new()
        };
        let image_name = format!("{name}_{i}{}", if jpeg { ".jpg" } else { ".png" });
        image_names.push(image_name.clone());
        images.push(GltfImage { name: image_name, bytes: data });
    }

    let mut taken_materials = BTreeSet::new();
    let mut material_names = Vec::new();
    for (i, m) in items(at(&root, "materials")).iter().enumerate() {
        let key = unique_in(&mut taken_materials, text(m, "name").unwrap_or_else(|| format!("material{i}")));
        material_names.push(key.clone());
        let mut material = Material::default();
        let pbr = at(m, "pbrMetallicRoughness");
        if let Some(c) = floats_of(at(pbr, "baseColorFactor"), 4) {
            material.tint = colors::Color::new(to_srgb(c[0]), to_srgb(c[1]), to_srgb(c[2]), c[3]);
        }
        // A texture's image name (and the material's filter from its sampler), or "".
        let mut second_uvs = false;
        let mut texture_of = |owner: &Value, slot: &str, material: &mut Material| -> String {
            let info = at(owner, slot);
            if !info.is_object() {
                return String::new();
            }
            if at(info, "texCoord").as_u64().unwrap_or(0) != 0 {
                second_uvs = true;
            }
            let Some(t) = root.get("textures").and_then(|t| t.get(index_of(at(info, "index")).unwrap_or(0))) else {
                return String::new();
            };
            match (t.get("sampler"), root.get("samplers")) {
                (Some(s), Some(samplers)) => {
                    let s = index_of(s).and_then(|s| samplers.get(s)).unwrap_or(&NULL);
                    if at(s, "magFilter").as_u64().unwrap_or(9729) == 9729 {
                        material.texture_filter = Filter::Linear;
                    }
                }
                // glTF's default sampler is smooth.
                _ => material.texture_filter = Filter::Linear,
            }
            image_names.get(index_of(at(t, "source")).unwrap_or(0)).cloned().unwrap_or_default()
        };
        material.texture = texture_of(pbr, "baseColorTexture", &mut material);
        material.metallic = float(at(pbr, "metallicFactor"), 1.0).clamp(0.0, 1.0);
        material.roughness = float(at(pbr, "roughnessFactor"), 1.0).clamp(0.0, 1.0);
        material.metal_rough = texture_of(pbr, "metallicRoughnessTexture", &mut material);
        material.normal = texture_of(m, "normalTexture", &mut material);
        if !material.normal.is_empty() {
            material.normal_scale = float(at(at(m, "normalTexture"), "scale"), 1.0);
        }
        material.occlusion = texture_of(m, "occlusionTexture", &mut material);
        if !material.occlusion.is_empty() {
            material.occlusion_strength = float(at(at(m, "occlusionTexture"), "strength"), 1.0).clamp(0.0, 1.0);
        }
        material.emission_texture = texture_of(m, "emissiveTexture", &mut material);
        if second_uvs {
            r.notes.push(format!("material {key} uses a second set of UVs: the first is used"));
        }
        let alpha = text(m, "alphaMode").unwrap_or_else(|| "OPAQUE".into());
        if alpha == "MASK" {
            material.alpha_cutoff = float(at(m, "alphaCutoff"), 0.5).clamp(0.001, 1.0);
        }
        if alpha == "OPAQUE" {
            material.tint.a = 1.0;
        }
        material.double_sided = at(m, "doubleSided").as_bool().unwrap_or(false);
        if let Some(e) = floats_of(at(m, "emissiveFactor"), 3) {
            let strength = float(at(at(at(m, "extensions"), "KHR_materials_emissive_strength"), "emissiveStrength"), 1.0);
            material.emission = e[0].max(e[1]).max(e[2]) * strength;
        }
        if !material.emission_texture.is_empty() && m.get("emissiveFactor").is_none() {
            r.notes.push(format!("material {key}: an emission map without emissiveFactor does not glow"));
        }
        if at(m, "extensions").get("KHR_materials_unlit").is_some() {
            material.unlit = true;
        }
        file.materials.insert(key, material);
    }

    // ---- meshes: one per triangle primitive
    let mut taken_meshes = BTreeSet::new();
    let mut mesh_parts: Vec<Vec<String>> = Vec::new();
    for (i, m) in items(at(&root, "meshes")).iter().enumerate() {
        let base = text(m, "name").unwrap_or_else(|| format!("mesh{i}"));
        let mut parts = Vec::new();
        let primitives = items(at(m, "primitives"));
        for (p, prim) in primitives.iter().enumerate() {
            if at(prim, "mode").as_u64().unwrap_or(4) != 4 {
                r.notes.push(format!("mesh {base}: only triangles are read (a primitive of lines or points was left out)"));
                continue;
            }
            if prim.get("targets").is_some() {
                r.notes.push(format!("mesh {base}: morph targets are left out"));
            }
            let attributes = at(prim, "attributes");
            let Some(position) = attributes.get("POSITION") else { continue };
            let (positions, n) = r.floats(index_of(position));
            if n != 3 || positions.is_empty() {
                continue;
            }
            let count = positions.len() / 3;
            let mut mesh = Mesh::default();
            mesh.vertices = (0..count)
                .map(|v| super::Vertex3D::new(Vec3::new(positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]), Vec3::ZERO, Vec2::ZERO))
                .collect();
            if let Some(a) = attributes.get("NORMAL") {
                let (normals, n) = r.floats(index_of(a));
                if n == 3 && normals.len() == positions.len() {
                    for (v, vertex) in mesh.vertices.iter_mut().enumerate() {
                        vertex.normal = Vec3::new(normals[v * 3], normals[v * 3 + 1], normals[v * 3 + 2]);
                    }
                }
            }
            if let Some(a) = attributes.get("TEXCOORD_0") {
                let (uvs, n) = r.floats(index_of(a));
                if n == 2 && uvs.len() == count * 2 {
                    for (v, vertex) in mesh.vertices.iter_mut().enumerate() {
                        vertex.uv = Vec2::new(uvs[v * 2], uvs[v * 2 + 1]);
                    }
                }
            }
            if let Some(a) = attributes.get("COLOR_0") {
                let (tints, n) = r.floats(index_of(a));
                if (n == 3 || n == 4) && tints.len() == count * n {
                    for (v, vertex) in mesh.vertices.iter_mut().enumerate() {
                        let c = &tints[v * n..];
                        vertex.tint = colors::Color::new(to_srgb(c[0]), to_srgb(c[1]), to_srgb(c[2]), if n == 4 { c[3] } else { 1.0 });
                    }
                }
            }
            match prim.get("indices") {
                Some(ix) => {
                    mesh.indices = r.indices(index_of(ix));
                    // Indices past the vertices would read out of bounds later: drop those triangles.
                    if mesh.indices.iter().any(|&k| k as usize >= count) {
                        r.notes.push(format!("mesh {base}: triangles with missing vertices were left out"));
                        let good: Vec<u32> = mesh
                            .indices
                            .chunks_exact(3)
                            .filter(|t| t.iter().all(|&k| (k as usize) < count))
                            .flatten()
                            .copied()
                            .collect();
                        mesh.indices = good;
                    }
                    mesh.indices.truncate(mesh.indices.len() / 3 * 3);
                }
                None => index(&mut mesh),
            }
            if let Some(name) = index_of(at(prim, "material")).and_then(|k| material_names.get(k)) {
                mesh.material = name.clone();
            }
            // With some normals missing the rest would be dark: make them flat.
            let some = mesh.vertices.iter().any(|v| v.normal != Vec3::ZERO);
            let all = mesh.vertices.iter().all(|v| v.normal != Vec3::ZERO);
            if some && !all {
                flat_normals(&mut mesh);
            }
            let key = unique_in(&mut taken_meshes, if primitives.len() > 1 { format!("{base}.{p}") } else { base.clone() });
            file.meshes.insert(key.clone(), mesh);
            parts.push(key);
        }
        mesh_parts.push(parts);
    }

    // ---- nodes, parents first
    let nodes = items(at(&root, "nodes"));
    let node_count = nodes.len();
    let mut parent_of = vec![-1i32; node_count];
    for (i, n) in nodes.iter().enumerate() {
        for c in items(at(n, "children")) {
            if let Some(c) = index_of(c).filter(|&c| c < node_count) {
                parent_of[c] = i as i32;
            }
        }
    }
    let scene = index_of(at(&root, "scene")).unwrap_or(0);
    let roots: Vec<usize> = match root.get("scenes").and_then(|s| s.get(scene)) {
        Some(s) => items(at(s, "nodes")).iter().filter_map(index_of).filter(|&n| n < node_count).collect(),
        None => (0..node_count).filter(|&i| parent_of[i] < 0).collect(),
    };
    let mut taken_nodes = BTreeSet::new();
    let mut node_names = vec![String::new(); node_count];
    let mut visited = vec![false; node_count];
    let (mut skins, mut cameras) = (false, false);
    // Depth first without recursion, so a deep (or broken) tree cannot overflow the stack.
    let mut stack: Vec<(usize, i32)> = roots.iter().rev().map(|&i| (i, -1)).collect();
    while let Some((index, parent)) = stack.pop() {
        if visited[index] {
            continue;
        }
        visited[index] = true;
        let n = &nodes[index];
        let mut node = Node {
            name: unique_in(&mut taken_nodes, text(n, "name").unwrap_or_else(|| format!("node{index}"))),
            parent,
            ..Default::default()
        };
        node_names[index] = node.name.clone();
        if let Some(m) = floats_of(at(n, "matrix"), 16) {
            (node.position, node.rotation, node.scale) = decompose(&m);
        } else {
            node.position = vec3_of(at(n, "translation"), Vec3::ZERO);
            node.scale = vec3_of(at(n, "scale"), Vec3::splat(1.0));
            if let Some(q) = quat_of(at(n, "rotation")) {
                node.rotation = q;
            }
        }
        skins |= n.get("skin").is_some();
        cameras |= n.get("camera").is_some();
        let parts = index_of(at(n, "mesh")).and_then(|m| mesh_parts.get(m)).cloned().unwrap_or_default();
        if let Some(first) = parts.first() {
            node.mesh = first.clone();
        }
        let me = file.nodes.len() as i32;
        let node_name = node.name.clone();
        file.nodes.push(node);
        for (p, part) in parts.iter().enumerate().skip(1) {
            file.nodes.push(Node {
                name: unique_in(&mut taken_nodes, format!("{node_name}.{p}")),
                parent: me,
                mesh: part.clone(),
                ..Default::default()
            });
        }
        let children: Vec<usize> = items(at(n, "children")).iter().filter_map(index_of).filter(|&c| c < node_count).collect();
        for &c in children.iter().rev() {
            stack.push((c, me));
        }
    }
    if skins {
        r.notes.push("skins (bones) are left out: the meshes keep their rest shape".into());
    }
    if cameras {
        r.notes.push("cameras are left out".into());
    }
    // Meshes that no node of the scene draws still come in, on a node of their own.
    if node_count == 0 {
        let keys: Vec<String> = file.meshes.keys().cloned().collect();
        for key in keys {
            file.nodes.push(Node { name: unique_in(&mut taken_nodes, key.clone()), mesh: key, ..Default::default() });
        }
    }

    // ---- animations
    let mut taken_animations = BTreeSet::new();
    for (i, a) in items(at(&root, "animations")).iter().enumerate() {
        let key = unique_in(&mut taken_animations, text(a, "name").unwrap_or_else(|| format!("animation{i}")));
        let mut animation = Animation::default();
        let samplers = items(at(a, "samplers"));
        for c in items(at(a, "channels")) {
            let target = at(c, "target");
            let path = text(target, "path").unwrap_or_default();
            let node = index_of(at(target, "node")).unwrap_or(node_count);
            let sampler = index_of(at(c, "sampler")).unwrap_or(samplers.len());
            if node >= node_count || node_names[node].is_empty() || sampler >= samplers.len() {
                continue;
            }
            let property = match path.as_str() {
                "translation" => Property::Position,
                "rotation" => Property::Rotation,
                "scale" => Property::Scale,
                _ => {
                    r.notes.push(format!("animation {key}: {path} tracks are left out"));
                    continue;
                }
            };
            let s = &samplers[sampler];
            let interpolation = text(s, "interpolation").unwrap_or_else(|| "LINEAR".into());
            let times = r.floats(index_of(at(s, "input"))).0;
            let mut values = r.floats(index_of(at(s, "output"))).0;
            let width = if property == Property::Rotation { 4 } else { 3 };
            if interpolation == "CUBICSPLINE" {
                r.notes.push(format!("animation {key}: cubic curves become straight lines between their keys"));
                values = values.chunks_exact(3 * width).flat_map(|k| k[width..2 * width].to_vec()).collect();
            }
            if values.len() != times.len() * width {
                continue;
            }
            animation.tracks.push(Track { node: node_names[node].clone(), property, step: interpolation == "STEP", times, values });
        }
        file.animations.insert(key, animation);
    }

    // ---- what only BitMotor has, from export_glb
    let extra = at(at(&root, "extras"), "BitMotor");
    if let Some(animations) = extra.get("Animations").and_then(Value::as_object) {
        for (key, a) in animations {
            let animation = file.animations.entry(key.clone()).or_default();
            if let Some(d) = a.get("Duration").and_then(Value::as_f64) {
                animation.duration = Some(d as f32);
            }
            animation.looping = at(a, "Loop").as_bool().unwrap_or(true);
            if let Some(events) = a.get("Events").and_then(Value::as_object) {
                for (event, times) in events {
                    let list = animation.events.entry(event.clone()).or_default();
                    list.extend(items(times).iter().filter_map(Value::as_f64).map(|t| t as f32));
                }
            }
        }
    }
    if let Some(sockets) = extra.get("Sockets").and_then(Value::as_object) {
        for (key, s) in sockets {
            let mut socket = Socket {
                node: text(s, "Node").unwrap_or_default(),
                position: vec3_of(at(s, "Position"), Vec3::ZERO),
                ..Default::default()
            };
            if let Some(q) = quat_of(at(s, "Rotation")) {
                socket.rotation = q;
            }
            file.sockets.insert(key.clone(), socket);
        }
    }
    let mut notes = std::mem::take(&mut r.notes);
    notes.sort();
    notes.dedup();
    Some(GltfImport { file, images, notes })
}

// ---------------------------------------------------------------- export

#[derive(Default)]
struct Writer {
    views: Vec<Value>,
    accessors: Vec<Value>,
    bin: Vec<u8>,
}

impl Writer {
    /// Bytes into the buffer (aligned to 4) as a bufferView; returns its index.
    fn view(&mut self, data: &[u8], target: u32) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let offset = self.bin.len();
        self.bin.extend_from_slice(data);
        let mut view = json!({"buffer": 0, "byteOffset": offset, "byteLength": data.len()});
        if target != 0 {
            view["target"] = json!(target);
        }
        self.views.push(view);
        self.views.len() - 1
    }

    fn accessor(&mut self, values: &[f32], components: usize, kind: &str, target: u32, bounds: bool) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": values.len() / components, "type": kind});
        if bounds && !values.is_empty() {
            let mut lo = values[..components].to_vec();
            let mut hi = lo.clone();
            for (i, &v) in values.iter().enumerate() {
                let k = i % components;
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn indices(&mut self, values: &[u32]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, 34963);
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": values.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }
}

/// Writes the model as a .glb, with what glTF has no place for (sockets, events) in its extras.
pub fn export_glb(file: &ModelFile) -> Vec<u8> {
    let mut w = Writer::default();
    let mut root = Map::new();
    root.insert("asset".into(), json!({"version": "2.0", "generator": "BitMotor"}));
    let mut extensions = BTreeSet::new();

    // Materials, with their textures by path.
    let (mut materials, mut images, mut samplers, mut textures) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut material_index = BTreeMap::new();
    let mut image_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut texture_index: BTreeMap<(String, u32), usize> = BTreeMap::new();
    for (key, m) in &file.materials {
        let mut material = json!({"name": key});
        let mut pbr = json!({
            "baseColorFactor": [to_linear(m.tint.r), to_linear(m.tint.g), to_linear(m.tint.b), m.tint.a],
            "metallicFactor": m.metallic,
            "roughnessFactor": m.roughness,
        });
        // The texture for an image (one per image and filter), by index.
        let mut texture = |image: &str| -> usize {
            let source = *image_index.entry(image.to_string()).or_insert_with(|| {
                images.push(json!({"uri": image}));
                images.len() - 1
            });
            let filter = if m.texture_filter == Filter::Linear { 9729 } else { 9728 };
            *texture_index.entry((image.to_string(), filter)).or_insert_with(|| {
                samplers.push(json!({"magFilter": filter, "minFilter": filter}));
                textures.push(json!({"source": source, "sampler": samplers.len() - 1}));
                textures.len() - 1
            })
        };
        if !m.texture.is_empty() {
            pbr["baseColorTexture"] = json!({"index": texture(&m.texture)});
        }
        if !m.metal_rough.is_empty() {
            pbr["metallicRoughnessTexture"] = json!({"index": texture(&m.metal_rough)});
        }
        material["pbrMetallicRoughness"] = pbr;
        if !m.normal.is_empty() {
            material["normalTexture"] = json!({"index": texture(&m.normal)});
            if m.normal_scale != 1.0 {
                material["normalTexture"]["scale"] = json!(m.normal_scale);
            }
        }
        if !m.occlusion.is_empty() {
            material["occlusionTexture"] = json!({"index": texture(&m.occlusion)});
            if m.occlusion_strength != 1.0 {
                material["occlusionTexture"]["strength"] = json!(m.occlusion_strength);
            }
        }
        if !m.emission_texture.is_empty() {
            material["emissiveTexture"] = json!({"index": texture(&m.emission_texture)});
        }
        if m.alpha_cutoff > 0.0 {
            material["alphaMode"] = json!("MASK");
            material["alphaCutoff"] = json!(m.alpha_cutoff);
        }
        if m.double_sided {
            material["doubleSided"] = json!(true);
        }
        let mut material_extensions = Map::new();
        if m.emission > 0.0 {
            let e = m.emission.min(1.0);
            material["emissiveFactor"] = json!([e, e, e]);
            if m.emission > 1.0 {
                material_extensions.insert("KHR_materials_emissive_strength".into(), json!({"emissiveStrength": m.emission}));
                extensions.insert("KHR_materials_emissive_strength");
            }
        }
        if m.unlit {
            material_extensions.insert("KHR_materials_unlit".into(), json!({}));
            extensions.insert("KHR_materials_unlit");
        }
        if !material_extensions.is_empty() {
            material["extensions"] = Value::Object(material_extensions);
        }
        if m.tint.a < 1.0 && m.alpha_cutoff <= 0.0 {
            material["alphaMode"] = json!("BLEND");
        }
        materials.push(material);
        material_index.insert(key.clone(), materials.len() - 1);
    }

    // Meshes: one primitive each.
    let mut meshes = Vec::new();
    let mut mesh_index = BTreeMap::new();
    for (key, original) in &file.meshes {
        if original.vertices.is_empty() {
            continue;
        }
        let mut mesh = original.clone();
        index(&mut mesh);
        if mesh.indices.is_empty() {
            continue;
        }
        if !mesh.vertices.iter().all(|v| v.normal != Vec3::ZERO) {
            flat_normals(&mut mesh);
        }
        let (mut positions, mut normals, mut uvs, mut tints) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut any_uv, mut any_color) = (false, false);
        for v in &mesh.vertices {
            positions.extend_from_slice(&[v.position.x, v.position.y, v.position.z]);
            normals.extend_from_slice(&[v.normal.x, v.normal.y, v.normal.z]);
            uvs.extend_from_slice(&[v.uv.x, v.uv.y]);
            tints.extend_from_slice(&[to_linear(v.tint.r), to_linear(v.tint.g), to_linear(v.tint.b), v.tint.a]);
            any_uv |= v.uv != Vec2::ZERO;
            any_color |= v.tint != colors::WHITE;
        }
        let mut attributes = json!({
            "POSITION": w.accessor(&positions, 3, "VEC3", 34962, true),
            "NORMAL": w.accessor(&normals, 3, "VEC3", 34962, false),
        });
        if any_uv {
            attributes["TEXCOORD_0"] = json!(w.accessor(&uvs, 2, "VEC2", 34962, false));
        }
        if any_color {
            attributes["COLOR_0"] = json!(w.accessor(&tints, 4, "VEC4", 34962, false));
        }
        let mut primitive = json!({"attributes": attributes, "indices": w.indices(&mesh.indices), "mode": 4});
        if let Some(&found) = material_index.get(&mesh.material) {
            primitive["material"] = json!(found);
        }
        meshes.push(json!({"name": key, "primitives": [primitive]}));
        mesh_index.insert(key.clone(), meshes.len() - 1);
    }

    // Nodes and the scene.
    let mut nodes = Vec::new();
    let mut scene = Vec::new();
    for (i, n) in file.nodes.iter().enumerate() {
        let mut node = json!({"name": n.name});
        if let Some(&found) = mesh_index.get(&n.mesh) {
            node["mesh"] = json!(found);
        }
        if n.position != Vec3::ZERO {
            node["translation"] = json!([n.position.x, n.position.y, n.position.z]);
        }
        if n.rotation != Quat::IDENTITY {
            let q = n.rotation.normalized();
            node["rotation"] = json!([q.x, q.y, q.z, q.w]);
        }
        if n.scale != Vec3::splat(1.0) {
            node["scale"] = json!([n.scale.x, n.scale.y, n.scale.z]);
        }
        let children: Vec<usize> = (i + 1..file.nodes.len()).filter(|&c| file.nodes[c].parent == i as i32).collect();
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        nodes.push(node);
        if n.parent < 0 || n.parent >= i as i32 {
            scene.push(i);
        }
    }

    // Animations, and what glTF has no place for in the extras.
    let mut animations = Vec::new();
    let mut extra_animations = Map::new();
    for (key, a) in &file.animations {
        let (mut samplers_of, mut channels) = (Vec::new(), Vec::new());
        for t in &a.tracks {
            let node = file.find_node(&t.node);
            let width = if t.property == Property::Rotation { 4 } else { 3 };
            if node < 0 || t.times.is_empty() || t.values.len() != t.times.len() * width {
                continue;
            }
            let input = w.accessor(&t.times, 1, "SCALAR", 0, true);
            let output = w.accessor(&t.values, width, if width == 4 { "VEC4" } else { "VEC3" }, 0, false);
            samplers_of.push(json!({"input": input, "output": output, "interpolation": if t.step { "STEP" } else { "LINEAR" }}));
            let path = match t.property {
                Property::Position => "translation",
                Property::Rotation => "rotation",
                Property::Scale => "scale",
            };
            channels.push(json!({"sampler": samplers_of.len() - 1, "target": {"node": node, "path": path}}));
        }
        if !channels.is_empty() {
            animations.push(json!({"name": key, "samplers": samplers_of, "channels": channels}));
        }
        let mut info = Map::new();
        if let Some(d) = a.duration {
            info.insert("Duration".into(), json!(d));
        }
        if !a.looping {
            info.insert("Loop".into(), json!(false));
        }
        if !a.events.is_empty() {
            info.insert("Events".into(), json!(a.events));
        }
        extra_animations.insert(key.clone(), Value::Object(info));
    }
    let mut extra = Map::new();
    if !extra_animations.is_empty() {
        extra.insert("Animations".into(), Value::Object(extra_animations));
    }
    if !file.sockets.is_empty() {
        let sockets: Map<String, Value> = file
            .sockets
            .iter()
            .map(|(key, s)| {
                (key.clone(), json!({
                    "Node": s.node,
                    "Position": [s.position.x, s.position.y, s.position.z],
                    "Rotation": [s.rotation.x, s.rotation.y, s.rotation.z, s.rotation.w],
                }))
            })
            .collect();
        extra.insert("Sockets".into(), Value::Object(sockets));
    }

    let mut put = |key: &str, list: Vec<Value>| {
        if !list.is_empty() {
            root.insert(key.into(), Value::Array(list));
        }
    };
    put("materials", materials);
    put("images", images);
    put("samplers", samplers);
    put("textures", textures);
    put("meshes", meshes);
    put("nodes", nodes);
    put("animations", animations);
    put("accessors", std::mem::take(&mut w.accessors));
    put("bufferViews", std::mem::take(&mut w.views));
    root.insert("scenes".into(), json!([{"nodes": scene}]));
    root.insert("scene".into(), json!(0));
    if !extra.is_empty() {
        root.insert("extras".into(), json!({"BitMotor": extra}));
    }
    if !extensions.is_empty() {
        root.insert("extensionsUsed".into(), json!(extensions));
    }
    while w.bin.len() % 4 != 0 {
        w.bin.push(0);
    }
    if !w.bin.is_empty() {
        root.insert("buffers".into(), json!([{"byteLength": w.bin.len()}]));
    }
    let mut text = Value::Object(root).to_string();
    while text.len() % 4 != 0 {
        text.push(' ');
    }

    let mut out = Vec::new();
    write_u32(&mut out, GLB_MAGIC);
    write_u32(&mut out, 2);
    write_u32(&mut out, (12 + 8 + text.len() + if w.bin.is_empty() { 0 } else { 8 + w.bin.len() }) as u32);
    write_u32(&mut out, text.len() as u32);
    write_u32(&mut out, JSON_CHUNK);
    out.extend_from_slice(text.as_bytes());
    if !w.bin.is_empty() {
        write_u32(&mut out, w.bin.len() as u32);
        write_u32(&mut out, BIN_CHUNK);
        out.extend_from_slice(&w.bin);
    }
    out
}
