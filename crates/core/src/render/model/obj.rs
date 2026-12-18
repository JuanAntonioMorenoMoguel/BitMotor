//! Wavefront OBJ (and MTL) to and from ModelFile.

use super::file::{self, Material, Mesh, ModelFile, Node};
use super::modeling::{flat_normals, index, pose, transform_all, unique_name, Part};
use super::Vertex3D;
use crate::colors::{self, Color};
use crate::math::{Vec2, Vec3};
use std::collections::{BTreeMap, HashMap};

/// The two texts of an OBJ export.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjFiles {
    pub obj: String,
    pub mtl: String,
}

fn trim(s: &str) -> &str {
    s.trim_matches(|c| c == ' ' || c == '\t' || c == '\r')
}

fn words(line: &str) -> Vec<&str> {
    line.split([' ', '\t']).filter(|w| !w.is_empty()).collect()
}

fn to_float(s: &str, fallback: f32) -> f32 {
    let s = s.strip_prefix('+').unwrap_or(s);
    s.parse::<f32>().unwrap_or(fallback)
}

fn to_int(s: &str) -> i64 {
    // Like from_chars: the leading number, whatever follows.
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && c == '-')))
        .map_or(s.len(), |(i, _)| i);
    s[..end].parse().unwrap_or(0)
}

fn lines(text: &str, mut each: impl FnMut(&str)) {
    for raw in text.split('\n') {
        let mut line = trim(raw);
        if let Some(hash) = line.find('#') {
            line = trim(&line[..hash]);
        }
        if !line.is_empty() {
            each(line);
        }
    }
}

/// The text after the first word (names with spaces).
fn rest(line: &str) -> String {
    match line.find([' ', '\t']) {
        Some(space) => trim(&line[space..]).to_string(),
        None => String::new(),
    }
}

fn read_mtl(mtl: &str) -> BTreeMap<String, Material> {
    let mut out: BTreeMap<String, Material> = BTreeMap::new();
    let mut current: Option<String> = None;
    lines(mtl, |line| {
        let w = words(line);
        if w[0] == "newmtl" {
            let name = rest(line);
            out.entry(name.clone()).or_default();
            current = Some(name);
            return;
        }
        let Some(m) = current.as_ref().and_then(|c| out.get_mut(c)) else { return };
        match w[0] {
            "Kd" if w.len() >= 4 => {
                m.tint.r = to_float(w[1], 0.0);
                m.tint.g = to_float(w[2], 0.0);
                m.tint.b = to_float(w[3], 0.0);
            }
            "d" if w.len() >= 2 => m.tint.a = to_float(w[1], 1.0),
            "Tr" if w.len() >= 2 => m.tint.a = 1.0 - to_float(w[1], 0.0),
            "Ke" if w.len() >= 4 => {
                m.emission = to_float(w[1], 0.0).max(to_float(w[2], 0.0)).max(to_float(w[3], 0.0))
            }
            "illum" if w.len() >= 2 => m.unlit = to_int(w[1]) == 0,
            // Options (-s, -o...) come before the file name, which is last.
            "map_Kd" => m.texture = w[w.len() - 1].replace('\\', "/"),
            _ => {}
        }
    });
    out
}

struct Piece {
    object: String,
    material: String,
    mesh: Mesh,
    seen: HashMap<(i64, i64, i64), u32>,
}

/// Reads an OBJ (and its MTL, which may be empty): one mesh and node per object and material.
pub fn import_obj(obj: &str, mtl: &str, name: &str) -> Option<ModelFile> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut tints: Vec<Color> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut file = ModelFile { materials: read_mtl(mtl), ..Default::default() };

    let mut pieces: Vec<Piece> = Vec::new();
    let mut object = String::from("mesh");
    let mut material = String::new();
    let mut warnings = 0;
    let resolve = |index: i64, count: usize| -> i64 {
        if index > 0 {
            index - 1
        } else if index < 0 {
            count as i64 + index
        } else {
            -1
        }
    };

    lines(obj, |line| {
        let w = words(line);
        match w[0] {
            "v" if w.len() >= 4 => {
                positions.push(Vec3::new(to_float(w[1], 0.0), to_float(w[2], 0.0), to_float(w[3], 0.0)));
                tints.push(if w.len() >= 7 {
                    Color::new(to_float(w[4], 1.0), to_float(w[5], 1.0), to_float(w[6], 1.0), 1.0)
                } else {
                    colors::WHITE
                });
            }
            // OBJ's V goes up, BitMotor's down.
            "vt" if w.len() >= 3 => uvs.push(Vec2::new(to_float(w[1], 0.0), 1.0 - to_float(w[2], 0.0))),
            "vt" if w.len() == 2 => uvs.push(Vec2::new(to_float(w[1], 0.0), 1.0)),
            "vn" if w.len() >= 4 => {
                let n = Vec3::new(to_float(w[1], 0.0), to_float(w[2], 0.0), to_float(w[3], 0.0));
                normals.push(if n.length_squared() > 0.0 { n.normalize() } else { Vec3::ZERO });
            }
            "o" | "g" => {
                let next = rest(line);
                object = if next.is_empty() { "mesh".into() } else { next };
            }
            "usemtl" => material = rest(line),
            "f" if w.len() >= 4 => {
                let at = match pieces.iter().position(|p| p.object == object && p.material == material) {
                    Some(i) => i,
                    None => {
                        pieces.push(Piece {
                            object: object.clone(),
                            material: material.clone(),
                            mesh: Mesh::default(),
                            seen: HashMap::new(),
                        });
                        pieces.len() - 1
                    }
                };
                let p = &mut pieces[at];
                let mut corners: Vec<u32> = Vec::new();
                for c in &w[1..] {
                    let mut parts = c.splitn(3, '/');
                    let vi = to_int(parts.next().unwrap_or(""));
                    let ti = parts.next().map_or(0, to_int);
                    let ni = parts.next().map_or(0, to_int);
                    let v = resolve(vi, positions.len());
                    let t = resolve(ti, uvs.len());
                    let n = resolve(ni, normals.len());
                    if v < 0 || v >= positions.len() as i64 {
                        warnings += 1;
                        return;
                    }
                    let key = (
                        v,
                        if t < uvs.len() as i64 { t } else { -1 },
                        if n < normals.len() as i64 { n } else { -1 },
                    );
                    let next = p.mesh.vertices.len() as u32;
                    let id = *p.seen.entry(key).or_insert_with(|| {
                        let mut vertex = Vertex3D::new(positions[v as usize], Vec3::ZERO, Vec2::ZERO);
                        vertex.tint = tints[v as usize];
                        if key.1 >= 0 {
                            vertex.uv = uvs[key.1 as usize];
                        }
                        if key.2 >= 0 {
                            vertex.normal = normals[key.2 as usize];
                        }
                        p.mesh.vertices.push(vertex);
                        next
                    });
                    corners.push(id);
                }
                for k in 1..corners.len() - 1 {
                    p.mesh.indices.extend_from_slice(&[corners[0], corners[k], corners[k + 1]]);
                }
            }
            _ => {}
        }
    });
    if warnings > 0 {
        crate::warn!("{name}: {warnings} faces point at vertices that do not exist (skipped)");
    }

    pieces.retain(|p| !p.mesh.indices.is_empty());
    if pieces.is_empty() {
        crate::error!("{name}: no faces");
        return None;
    }
    let mut per_object: HashMap<String, i32> = HashMap::new();
    for p in &pieces {
        *per_object.entry(p.object.clone()).or_default() += 1;
    }
    for mut p in pieces {
        if !p.material.is_empty() {
            file.materials.entry(p.material.clone()).or_default();
            p.mesh.material = p.material.clone();
        }
        // A mesh with normals on some vertices only: the rest would be dark, so make them all flat.
        let some = p.mesh.vertices.iter().any(|v| v.normal != Vec3::ZERO);
        let all = p.mesh.vertices.iter().all(|v| v.normal != Vec3::ZERO);
        if some && !all {
            flat_normals(&mut p.mesh);
        }
        let base = if per_object[&p.object] > 1 && !p.material.is_empty() {
            format!("{}.{}", p.object, p.material)
        } else {
            p.object.clone()
        };
        let mesh_name = unique_name(&file, Part::Mesh, &base);
        file.meshes.insert(mesh_name.clone(), p.mesh);
        let node = Node { name: unique_name(&file, Part::Node, &base), mesh: mesh_name, ..Default::default() };
        file.nodes.push(node);
    }
    Some(file)
}

/// Writes the model, posed at `seconds` of `animation` (or at rest), as OBJ and MTL texts.
pub fn export_obj(model: &ModelFile, mtl_name: &str, animation: &str, seconds: f32) -> ObjFiles {
    let num = file::number_text;
    let mut out = ObjFiles { obj: "# BitMotor .bitmodel export\n".into(), mtl: String::new() };
    if !model.materials.is_empty() {
        out.obj += &format!("mtllib {mtl_name}\n");
    }
    let posed = pose(model, animation, seconds);
    let mut vertex_base = 1usize;
    for (i, node) in model.nodes.iter().enumerate() {
        let Some(found) = model.meshes.get(&node.mesh) else { continue };
        if found.vertices.is_empty() {
            continue;
        }
        let mut mesh = found.clone();
        index(&mut mesh);
        transform_all(&mut mesh, &posed[i]);
        let tinted = mesh.vertices.iter().any(|v| v.tint != colors::WHITE);
        let uvs = mesh.vertices.iter().any(|v| v.uv != Vec2::ZERO);
        let normals = mesh.vertices.iter().any(|v| v.normal != Vec3::ZERO);
        out.obj += &format!("o {}\n", if node.name.is_empty() { &node.mesh } else { &node.name });
        if !mesh.material.is_empty() && model.materials.contains_key(&mesh.material) {
            out.obj += &format!("usemtl {}\n", mesh.material);
        }
        for v in &mesh.vertices {
            out.obj += &format!("v {} {} {}", num(v.position.x), num(v.position.y), num(v.position.z));
            if tinted {
                out.obj += &format!(" {} {} {}", num(v.tint.r), num(v.tint.g), num(v.tint.b));
            }
            out.obj += "\n";
        }
        if uvs {
            for v in &mesh.vertices {
                out.obj += &format!("vt {} {}\n", num(v.uv.x), num(1.0 - v.uv.y));
            }
        }
        if normals {
            for v in &mesh.vertices {
                out.obj += &format!("vn {} {} {}\n", num(v.normal.x), num(v.normal.y), num(v.normal.z));
            }
        }
        for t in mesh.indices.chunks_exact(3) {
            out.obj += "f";
            for &k in t {
                let n = (vertex_base + k as usize).to_string();
                out.obj += &match (uvs, normals) {
                    (true, true) => format!(" {n}/{n}/{n}"),
                    (true, false) => format!(" {n}/{n}"),
                    (false, true) => format!(" {n}//{n}"),
                    (false, false) => format!(" {n}"),
                };
            }
            out.obj += "\n";
        }
        vertex_base += mesh.vertices.len();
    }
    for (key, m) in &model.materials {
        out.mtl += &format!("newmtl {key}\n");
        out.mtl += &format!("Kd {} {} {}\n", num(m.tint.r), num(m.tint.g), num(m.tint.b));
        if m.tint.a < 1.0 {
            out.mtl += &format!("d {}\n", num(m.tint.a));
        }
        if m.emission > 0.0 {
            let e = num(m.emission);
            out.mtl += &format!("Ke {e} {e} {e}\n");
        }
        out.mtl += if m.unlit { "illum 0\n" } else { "illum 1\n" };
        if !m.texture.is_empty() {
            out.mtl += &format!("map_Kd {}\n", m.texture);
        }
        out.mtl += "\n";
    }
    out
}
