//! Building and changing models as data (ModelFile): primitives, mesh edits, names, keys of animations,
//! checks, and OBJ and glTF files. Everything here is plain functions on plain data, with no window or GPU, so
//! a model editor (BitModel), a tool or a game that makes models by code use the same steps, and the same
//! input always gives the same result.
//!     let mut file = ModelFile::default();
//!     let mut tower = modeling::cylinder(0.5, 2.0, 8);
//!     let top = modeling::faces_facing(&tower, vec3(0.0, 1.0, 0.0), 1.0);
//!     let top = modeling::inset(&mut tower, &top, 0.3);
//!     modeling::extrude(&mut tower, &top, -0.2);           // a hollow on top
//!     modeling::paint(&mut tower, &top, colors::SLATE);
//! Faces are triangles, numbered by their place in indices (face f is indices[3f], [3f+1], [3f+2]). A mesh
//! with no indices is given them by the first edit. Edits that need a face to have vertices of its own (paint,
//! UVs, flipping) copy its vertices first, so neighbouring faces keep theirs.

use super::file::{self, Animation, Mesh, ModelFile, Node, Property, Track};
use super::{Mesh as LiveMesh, Vertex3D};
use crate::colors::Color;
use crate::math::{Mat4, Quat, Vec2, Vec3, PI};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

pub use super::gltf::{export_glb, import_gltf, GltfImage, GltfImport};
pub use super::obj::{export_obj, import_obj, ObjFiles};

pub type Faces = Vec<u32>;

type Key3 = (i64, i64, i64);

/// A position rounded to a grid, so that corners in the same place compare equal.
fn place_key(p: Vec3) -> Key3 {
    let e = 1e-5f64;
    ((p.x as f64 / e).round() as i64, (p.y as f64 / e).round() as i64, (p.z as f64 / e).round() as i64)
}

fn lerp_vertex(a: &Vertex3D, b: &Vertex3D, t: f32) -> Vertex3D {
    let n = a.normal + (b.normal - a.normal) * t;
    Vertex3D {
        position: a.position + (b.position - a.position) * t,
        normal: if n.length_squared() > 0.0 { n.normalize() } else { Vec3::ZERO },
        uv: a.uv + (b.uv - a.uv) * t,
        tint: Color::new(
            a.tint.r + (b.tint.r - a.tint.r) * t,
            a.tint.g + (b.tint.g - a.tint.g) * t,
            a.tint.b + (b.tint.b - a.tint.b) * t,
            a.tint.a + (b.tint.a - a.tint.a) * t,
        ),
    }
}

/// The faces sorted, each once, and only the ones that exist.
fn clean(mesh: &Mesh, faces: &[u32]) -> Faces {
    let count = (mesh.indices.len() / 3) as u32;
    faces.iter().copied().filter(|&f| f < count).collect::<BTreeSet<_>>().into_iter().collect()
}

fn has_normals(mesh: &Mesh) -> bool {
    mesh.vertices.iter().any(|v| v.normal != Vec3::ZERO)
}

fn add_face(mesh: &mut Mesh, a: &Vertex3D, b: &Vertex3D, c: &Vertex3D, normals: bool) {
    let base = mesh.vertices.len() as u32;
    let n = (b.position - a.position).cross(c.position - a.position);
    let normal = if normals && n.length_squared() > 0.0 { n.normalize() } else { Vec3::ZERO };
    for v in [a, b, c] {
        mesh.vertices.push(Vertex3D { normal, ..*v });
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

/// The normal of a transform: (inverse)^T applied to a direction.
fn transform_normal(inverse: &Mat4, n: Vec3) -> Vec3 {
    let m = &inverse.m; // column-major: m[column * 4 + row]
    let r = Vec3::new(
        m[0] * n.x + m[1] * n.y + m[2] * n.z,
        m[4] * n.x + m[5] * n.y + m[6] * n.z,
        m[8] * n.x + m[9] * n.y + m[10] * n.z,
    );
    if r.length_squared() > 0.0 { r.normalize() } else { Vec3::ZERO }
}

// ---------------------------------------------------------------- primitives

/// A mesh that is already on the GPU side, and back.
pub fn from_mesh(mesh: &LiveMesh) -> Mesh {
    Mesh { material: String::new(), vertices: mesh.vertices().to_vec(), indices: mesh.indices().to_vec() }
}

pub fn to_mesh(mesh: &Mesh) -> LiveMesh {
    LiveMesh::new(mesh.vertices.clone(), mesh.indices.clone())
}

pub fn cube(size: Vec3) -> Mesh {
    from_mesh(&LiveMesh::cube(size))
}

pub fn sphere(radius: f32, segments: i32) -> Mesh {
    let mut mesh = from_mesh(&LiveMesh::sphere(radius, segments));
    // The rings at the poles make triangles with no area: drop them.
    let slivers: Faces = (0..face_count(&mesh) as u32).filter(|&f| face_normal(&mesh, f) == Vec3::ZERO).collect();
    delete(&mut mesh, &slivers);
    mesh
}

pub fn cylinder(radius: f32, height: f32, segments: i32) -> Mesh {
    from_mesh(&LiveMesh::cylinder(radius, height, segments))
}

/// Lying flat, facing +Y. `cells` squares along each side.
pub fn plane(size: Vec2, cells: i32) -> Mesh {
    let cells = cells.max(1);
    let mut mesh = Mesh::default();
    let up = Vec3::new(0.0, 1.0, 0.0);
    for z in 0..=cells {
        for x in 0..=cells {
            let (u, v) = (x as f32 / cells as f32, z as f32 / cells as f32);
            mesh.vertices.push(Vertex3D::new(Vec3::new((u - 0.5) * size.x, 0.0, (v - 0.5) * size.y), up, Vec2::new(u, v)));
        }
    }
    let row = (cells + 1) as u32;
    for z in 0..cells as u32 {
        for x in 0..cells as u32 {
            let a = z * row + x;
            let (b, c) = (a + 1, a + row);
            let d = c + 1;
            mesh.indices.extend([c, d, b, c, b, a]);
        }
    }
    mesh
}

/// Its tip at +height/2.
pub fn cone(radius: f32, height: f32, segments: i32) -> Mesh {
    let segments = segments.max(3);
    let h = height * 0.5;
    let mut mesh = Mesh::default();
    let tip = Vec3::new(0.0, h, 0.0);
    let vtx = |p: Vec3, uv: Vec2| Vertex3D::new(p, Vec3::ZERO, uv);
    for s in 0..segments {
        let a0 = 2.0 * PI * s as f32 / segments as f32;
        let a1 = 2.0 * PI * (s + 1) as f32 / segments as f32;
        let p0 = Vec3::new(a0.sin() * radius, -h, a0.cos() * radius);
        let p1 = Vec3::new(a1.sin() * radius, -h, a1.cos() * radius);
        let (u0, u1) = (s as f32 / segments as f32, (s + 1) as f32 / segments as f32);
        add_face(&mut mesh, &vtx(p0, Vec2::new(u0, 1.0)), &vtx(p1, Vec2::new(u1, 1.0)), &vtx(tip, Vec2::new((u0 + u1) * 0.5, 0.0)), true);
        add_face(
            &mut mesh,
            &vtx(Vec3::new(0.0, -h, 0.0), Vec2::new(0.5, 0.5)),
            &vtx(p1, Vec2::new(0.5 + a1.sin() * 0.5, 0.5 + a1.cos() * 0.5)),
            &vtx(p0, Vec2::new(0.5 + a0.sin() * 0.5, 0.5 + a0.cos() * 0.5)),
            true,
        );
    }
    mesh
}

// ---------------------------------------------------------------- looking at a mesh

pub fn face_count(mesh: &Mesh) -> i32 {
    (if mesh.indices.is_empty() { mesh.vertices.len() / 3 } else { mesh.indices.len() / 3 }) as i32
}

pub fn all_faces(mesh: &Mesh) -> Faces {
    (0..face_count(mesh) as u32).collect()
}

fn corners3(mesh: &Mesh, face: u32) -> [u32; 3] {
    if mesh.indices.is_empty() {
        return [face * 3, face * 3 + 1, face * 3 + 2];
    }
    let f = face as usize * 3;
    [mesh.indices[f], mesh.indices[f + 1], mesh.indices[f + 2]]
}

fn face_exists(mesh: &Mesh, face: u32) -> bool {
    face < face_count(mesh) as u32 && corners3(mesh, face).iter().all(|&i| (i as usize) < mesh.vertices.len())
}

/// Zero for a face with (almost) no area.
pub fn face_normal(mesh: &Mesh, face: u32) -> Vec3 {
    if !face_exists(mesh, face) {
        return Vec3::ZERO;
    }
    let [a, b, c] = corners3(mesh, face).map(|i| mesh.vertices[i as usize].position);
    let n = (b - a).cross(c - a);
    if n.length_squared() > 1e-14 { n.normalize() } else { Vec3::ZERO }
}

pub fn face_centre(mesh: &Mesh, face: u32) -> Vec3 {
    if !face_exists(mesh, face) {
        return Vec3::ZERO;
    }
    let [a, b, c] = corners3(mesh, face).map(|i| mesh.vertices[i as usize].position);
    (a + b + c) / 3.0
}

/// The faces whose normal is within `degrees` of `direction`.
pub fn faces_facing(mesh: &Mesh, direction: Vec3, degrees: f32) -> Faces {
    if direction.length_squared() == 0.0 {
        return Vec::new();
    }
    let d = direction.normalize();
    let limit = (degrees * PI / 180.0).cos();
    (0..face_count(mesh) as u32)
        .filter(|&f| {
            let n = face_normal(mesh, f);
            n.length_squared() > 0.0 && n.dot(d) >= limit - 1e-6
        })
        .collect()
}

/// The vertices the faces use, sorted, each once.
pub fn corners(mesh: &Mesh, faces: &[u32]) -> Vec<u32> {
    let mut set = BTreeSet::new();
    for &f in faces {
        if face_exists(mesh, f) {
            set.extend(corners3(mesh, f));
        }
    }
    set.into_iter().collect()
}

/// `vertices` and every other vertex in the same place: what moves together when a corner is dragged.
pub fn same_place(mesh: &Mesh, vertices: &[u32]) -> Vec<u32> {
    let places: BTreeSet<Key3> = vertices.iter().filter_map(|&v| mesh.vertices.get(v as usize)).map(|v| place_key(v.position)).collect();
    (0..mesh.vertices.len() as u32).filter(|&i| places.contains(&place_key(mesh.vertices[i as usize].position))).collect()
}

/// The faces that touch these faces through an edge or a corner, and so on until nothing more is reached.
pub fn connected(mesh: &Mesh, faces: &[u32]) -> Faces {
    let count = face_count(mesh) as u32;
    let mut by_place: HashMap<Key3, Vec<u32>> = HashMap::new();
    for f in 0..count {
        if face_exists(mesh, f) {
            for i in corners3(mesh, f) {
                by_place.entry(place_key(mesh.vertices[i as usize].position)).or_default().push(f);
            }
        }
    }
    let mut seen = vec![false; count as usize];
    let mut todo = Vec::new();
    for &f in faces {
        if face_exists(mesh, f) && !seen[f as usize] {
            seen[f as usize] = true;
            todo.push(f);
        }
    }
    while let Some(f) = todo.pop() {
        for i in corners3(mesh, f) {
            for &g in by_place.get(&place_key(mesh.vertices[i as usize].position)).map_or(&[][..], |v| v) {
                if !seen[g as usize] {
                    seen[g as usize] = true;
                    todo.push(g);
                }
            }
        }
    }
    (0..count).filter(|&f| seen[f as usize]).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

pub fn bounds_of(mesh: &Mesh) -> Bounds {
    let Some(first) = mesh.vertices.first() else { return Bounds::default() };
    mesh.vertices.iter().fold(Bounds { min: first.position, max: first.position }, |b, v| {
        let p = v.position;
        Bounds {
            min: Vec3::new(b.min.x.min(p.x), b.min.y.min(p.y), b.min.z.min(p.z)),
            max: Vec3::new(b.max.x.max(p.x), b.max.y.max(p.y), b.max.z.max(p.z)),
        }
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    pub face: u32,
    /// Along `direction`, in units of its length.
    pub distance: f32,
    pub point: Vec3,
}

/// The nearest face that a ray from `origin` towards `direction` meets, with the mesh placed by `world`.
pub fn raycast(mesh: &Mesh, world: &Mat4, origin: Vec3, direction: Vec3) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for f in 0..face_count(mesh) as u32 {
        if !face_exists(mesh, f) {
            continue;
        }
        let [a, b, c] = corners3(mesh, f).map(|i| world.transform_point(mesh.vertices[i as usize].position));
        // Möller–Trumbore, both sides.
        let (e1, e2) = (b - a, c - a);
        let p = direction.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-12 {
            continue;
        }
        let inv = 1.0 / det;
        let s = origin - a;
        let u = s.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = direction.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = e2.dot(q) * inv;
        if t < 0.0 {
            continue;
        }
        if best.is_none_or(|b| t < b.distance) {
            best = Some(Hit { face: f, distance: t, point: origin + direction * t });
        }
    }
    best
}

// ---------------------------------------------------------------- changing a mesh

/// Gives a mesh with no indices its indices, and drops triangles that point at vertices that do not exist.
pub fn index(mesh: &mut Mesh) {
    if mesh.indices.is_empty() {
        mesh.indices = (0..(mesh.vertices.len() / 3 * 3) as u32).collect();
        return;
    }
    let n = mesh.vertices.len() as u32;
    let kept: Vec<u32> = mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| i < n)).flatten().copied().collect();
    mesh.indices = kept;
}

/// Vertices nobody uses go away (the rest keep their order).
pub fn remove_unused(mesh: &mut Mesh) {
    index(mesh);
    let mut used = vec![false; mesh.vertices.len()];
    for &i in &mesh.indices {
        used[i as usize] = true;
    }
    let mut remap = vec![u32::MAX; mesh.vertices.len()];
    let mut kept = Vec::new();
    for (i, v) in mesh.vertices.iter().enumerate() {
        if used[i] {
            remap[i] = kept.len() as u32;
            kept.push(*v);
        }
    }
    for i in &mut mesh.indices {
        *i = remap[*i as usize];
    }
    mesh.vertices = kept;
}

/// Vertices equal in everything (position, normal, UV, colour) within `epsilon` become one.
pub fn weld(mesh: &mut Mesh, epsilon: f32) {
    index(mesh);
    let e = epsilon.max(1e-9) as f64;
    let q = |v: f32| (v as f64 / e).round() as i64;
    let mut seen: HashMap<[i64; 12], u32> = HashMap::new();
    let mut kept = Vec::new();
    let mut remap = Vec::with_capacity(mesh.vertices.len());
    for v in &mesh.vertices {
        let key = [
            q(v.position.x), q(v.position.y), q(v.position.z), q(v.normal.x), q(v.normal.y), q(v.normal.z),
            q(v.uv.x), q(v.uv.y), q(v.tint.r), q(v.tint.g), q(v.tint.b), q(v.tint.a),
        ];
        let index = *seen.entry(key).or_insert_with(|| {
            kept.push(*v);
            kept.len() as u32 - 1
        });
        remap.push(index);
    }
    for i in &mut mesh.indices {
        *i = remap[*i as usize];
    }
    mesh.vertices = kept;
    remove_unused(mesh);
}

/// Moves, turns or scales vertices (normals follow).
pub fn transform(mesh: &mut Mesh, vertices: &[u32], transform: &Mat4) {
    let inverse = transform.inverse();
    let mut done = BTreeSet::new();
    for &i in vertices {
        if i as usize >= mesh.vertices.len() || !done.insert(i) {
            continue;
        }
        let v = &mut mesh.vertices[i as usize];
        v.position = transform.transform_point(v.position);
        if v.normal != Vec3::ZERO {
            v.normal = transform_normal(&inverse, v.normal);
        }
    }
}

pub fn transform_all(mesh: &mut Mesh, matrix: &Mat4) {
    let all: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    transform(mesh, &all, matrix);
    // A mirroring transform turns the faces inside out: turn them back.
    let m = &matrix.m;
    let det = m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2]);
    if det < 0.0 {
        index(mesh);
        for t in mesh.indices.chunks_exact_mut(3) {
            t.swap(1, 2);
        }
    }
}

/// One normal per face (the low-poly look).
pub fn flat_normals(mesh: &mut Mesh) {
    index(mesh);
    let mut flat = Mesh::default();
    for t in mesh.indices.chunks_exact(3) {
        add_face(&mut flat, &mesh.vertices[t[0] as usize], &mesh.vertices[t[1] as usize], &mesh.vertices[t[2] as usize], true);
    }
    // Faces with no area keep a zero normal; give them the up direction so the mesh never falls back to flat
    // normals as a whole.
    for v in &mut flat.vertices {
        if v.normal == Vec3::ZERO {
            v.normal = Vec3::new(0.0, 1.0, 0.0);
        }
    }
    mesh.vertices = flat.vertices;
    mesh.indices = flat.indices;
    weld(mesh, 1e-5);
}

/// Normals shared by the vertices in the same place: rounded shading.
pub fn smooth_normals(mesh: &mut Mesh) {
    index(mesh);
    let mut sums: HashMap<Key3, Vec3> = HashMap::new();
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].position);
        let n = (b - a).cross(c - a); // its length weighs it by area
        for &i in t {
            *sums.entry(place_key(mesh.vertices[i as usize].position)).or_insert(Vec3::ZERO) += n;
        }
    }
    for v in &mut mesh.vertices {
        let n = sums.get(&place_key(v.position)).copied().unwrap_or(Vec3::ZERO);
        v.normal = if n.length_squared() > 0.0 { n.normalize() } else { Vec3::new(0.0, 1.0, 0.0) };
    }
    weld(mesh, 1e-5);
}

/// No normals in the file: BitMotor makes flat ones when it draws. The smallest files.
pub fn clear_normals(mesh: &mut Mesh) {
    for v in &mut mesh.vertices {
        v.normal = Vec3::ZERO;
    }
    weld(mesh, 1e-5);
}

/// The faces get vertices of their own (shared among themselves). The faces keep their numbers.
pub fn separate(mesh: &mut Mesh, faces: &[u32]) {
    index(mesh);
    let chosen = clean(mesh, faces);
    let mut copies: BTreeMap<u32, u32> = BTreeMap::new();
    for f in chosen {
        for k in 0..3 {
            let slot = f as usize * 3 + k;
            let i = mesh.indices[slot];
            let copy = match copies.get(&i) {
                Some(&c) => c,
                None => {
                    let c = mesh.vertices.len() as u32;
                    mesh.vertices.push(mesh.vertices[i as usize]);
                    copies.insert(i, c);
                    c
                }
            };
            mesh.indices[slot] = copy;
        }
    }
    remove_unused(mesh);
}

/// Turns the faces inside out.
pub fn flip(mesh: &mut Mesh, faces: &[u32]) {
    separate(mesh, faces);
    let chosen = clean(mesh, faces);
    for &f in &chosen {
        mesh.indices.swap(f as usize * 3 + 1, f as usize * 3 + 2);
    }
    for v in corners(mesh, &chosen) {
        mesh.vertices[v as usize].normal = mesh.vertices[v as usize].normal * -1.0;
    }
}

/// Removes the faces (and the vertices only they used). Faces after them move down.
pub fn delete(mesh: &mut Mesh, faces: &[u32]) {
    index(mesh);
    let gone: BTreeSet<u32> = clean(mesh, faces).into_iter().collect();
    let kept: Vec<u32> = mesh
        .indices
        .chunks_exact(3)
        .enumerate()
        .filter(|(f, _)| !gone.contains(&(*f as u32)))
        .flat_map(|(_, t)| t.iter().copied())
        .collect();
    mesh.indices = kept;
    remove_unused(mesh);
}

/// Pushes the faces out along their average normal by `distance` (negative: in) and closes the sides with new
/// faces. Returns the faces that moved (their numbers do not change).
pub fn extrude(mesh: &mut Mesh, faces: &[u32], distance: f32) -> Faces {
    index(mesh);
    let chosen = clean(mesh, faces);
    if chosen.is_empty() {
        return Vec::new();
    }
    let normals = has_normals(mesh);
    let mut direction = Vec3::ZERO;
    for &f in &chosen {
        let [a, b, c] = corners3(mesh, f).map(|i| mesh.vertices[i as usize].position);
        direction += (b - a).cross(c - a);
    }
    if direction.length_squared() == 0.0 {
        return chosen;
    }
    let direction = direction.normalize();

    // The edges around the outside of the region: the ones whose reverse is not in it.
    let mut edges = BTreeSet::new();
    for &f in &chosen {
        let c = corners3(mesh, f);
        for k in 0..3 {
            edges.insert((place_key(mesh.vertices[c[k] as usize].position), place_key(mesh.vertices[c[(k + 1) % 3] as usize].position)));
        }
    }
    let mut border = Vec::new();
    for &f in &chosen {
        let c = corners3(mesh, f);
        for k in 0..3 {
            let (a, b) = (mesh.vertices[c[k] as usize], mesh.vertices[c[(k + 1) % 3] as usize]);
            if !edges.contains(&(place_key(b.position), place_key(a.position))) {
                border.push((a, b));
            }
        }
    }

    // The region gets its own vertices and moves.
    separate(mesh, &chosen);
    let offset = direction * distance;
    for v in corners(mesh, &chosen) {
        mesh.vertices[v as usize].position += offset;
    }
    // The sides: a, b at the bottom and the same moved at the top, counter-clockwise from outside.
    for (a, b) in border {
        let ta = Vertex3D { position: a.position + offset, ..a };
        let tb = Vertex3D { position: b.position + offset, ..b };
        if distance >= 0.0 {
            add_face(mesh, &a, &b, &tb, normals);
            add_face(mesh, &a, &tb, &ta, normals);
        } else {
            add_face(mesh, &b, &a, &ta, normals);
            add_face(mesh, &b, &ta, &tb, normals);
        }
    }
    weld(mesh, 1e-5);
    chosen
}

/// Each face gets a smaller copy of itself inside (`amount` 0..1 of the way to its centre) and a ring of faces
/// around it. Returns the inner faces.
pub fn inset(mesh: &mut Mesh, faces: &[u32], amount: f32) -> Faces {
    index(mesh);
    let chosen = clean(mesh, faces);
    let amount = amount.clamp(0.0, 1.0);
    let normals = has_normals(mesh);
    for &f in &chosen {
        let outer = corners3(mesh, f).map(|i| mesh.vertices[i as usize]);
        let centre = (outer[0].position + outer[1].position + outer[2].position) / 3.0;
        let inner = outer.map(|o| Vertex3D { position: o.position + (centre - o.position) * amount, ..o });
        // The face itself becomes the inner one; the ring goes at the end.
        for (k, v) in inner.iter().enumerate() {
            mesh.indices[f as usize * 3 + k] = mesh.vertices.len() as u32;
            mesh.vertices.push(*v);
        }
        for k in 0..3 {
            let n = (k + 1) % 3;
            add_face(mesh, &outer[k], &outer[n], &inner[n], normals);
            add_face(mesh, &outer[k], &inner[n], &inner[k], normals);
        }
    }
    weld(mesh, 1e-5);
    chosen
}

/// Each face becomes four. Returns them all.
pub fn subdivide(mesh: &mut Mesh, faces: &[u32]) -> Faces {
    index(mesh);
    let chosen = clean(mesh, faces);
    let mut middles: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut middle = |mesh: &mut Mesh, a: u32, b: u32| {
        let key = (a.min(b), a.max(b));
        *middles.entry(key).or_insert_with(|| {
            let v = lerp_vertex(&mesh.vertices[key.0 as usize], &mesh.vertices[key.1 as usize], 0.5);
            mesh.vertices.push(v);
            mesh.vertices.len() as u32 - 1
        })
    };
    let mut out = Vec::new();
    for f in chosen {
        let [a, b, c] = corners3(mesh, f);
        let ab = middle(mesh, a, b);
        let bc = middle(mesh, b, c);
        let ca = middle(mesh, c, a);
        let base = f as usize * 3;
        mesh.indices[base..base + 3].copy_from_slice(&[ab, bc, ca]);
        out.push(f);
        for [x, y, z] in [[a, ab, ca], [ab, b, bc], [ca, bc, c]] {
            out.push((mesh.indices.len() / 3) as u32);
            mesh.indices.extend([x, y, z]);
        }
    }
    out.sort();
    out
}

/// Adds a copy mirrored across the plane where `axis` (0 X, 1 Y, 2 Z) is 0, then welds the seam.
pub fn mirror(mesh: &mut Mesh, axis: i32) {
    index(mesh);
    let axis = axis.clamp(0, 2);
    let mut flip = Vec3::splat(1.0);
    match axis {
        0 => flip.x = -1.0,
        1 => flip.y = -1.0,
        _ => flip.z = -1.0,
    }
    let mut copy = mesh.clone();
    transform_all(&mut copy, &Mat4::scale(flip));
    append(mesh, &copy, &Mat4::IDENTITY);
    weld(mesh, 1e-5);
}

/// Adds another mesh, placed by `transform`. Returns its faces.
pub fn append(mesh: &mut Mesh, other: &Mesh, matrix: &Mat4) -> Faces {
    index(mesh);
    let mut placed = other.clone();
    index(&mut placed);
    transform_all(&mut placed, matrix);
    let base = mesh.vertices.len() as u32;
    let first = (mesh.indices.len() / 3) as u32;
    mesh.vertices.extend_from_slice(&placed.vertices);
    mesh.indices.extend(placed.indices.iter().map(|i| base + i));
    (first..first + (placed.indices.len() / 3) as u32).collect()
}

/// Colours the faces (vertex colours).
pub fn paint(mesh: &mut Mesh, faces: &[u32], color: Color) {
    separate(mesh, faces);
    for v in corners(mesh, faces) {
        mesh.vertices[v as usize].tint = color;
    }
}

/// Points the faces at one colour of a palette texture: `columns` x `rows` cells, `cell` counted left to
/// right, top to bottom.
pub fn palette_uv(mesh: &mut Mesh, faces: &[u32], cell: i32, columns: i32, rows: i32) {
    let columns = columns.max(1);
    let rows = rows.max(1);
    let cell = cell.clamp(0, columns * rows - 1);
    let uv = Vec2::new(((cell % columns) as f32 + 0.5) / columns as f32, ((cell / columns) as f32 + 0.5) / rows as f32);
    separate(mesh, faces);
    for v in corners(mesh, faces) {
        mesh.vertices[v as usize].uv = uv;
    }
}

/// UVs projected from the side each face looks at most: `scale` texture repeats per unit.
pub fn box_uv(mesh: &mut Mesh, faces: &[u32], scale: f32) {
    index(mesh);
    let chosen = clean(mesh, faces);
    // Every face on its own vertices: neighbours may look at different sides.
    for &f in &chosen {
        for k in 0..3 {
            let slot = f as usize * 3 + k;
            mesh.vertices.push(mesh.vertices[mesh.indices[slot] as usize]);
            mesh.indices[slot] = mesh.vertices.len() as u32 - 1;
        }
    }
    for &f in &chosen {
        let n = face_normal(mesh, f);
        let a = Vec3::new(n.x.abs(), n.y.abs(), n.z.abs());
        for k in 0..3 {
            let v = &mut mesh.vertices[mesh.indices[f as usize * 3 + k] as usize];
            let p = v.position * scale;
            v.uv = if a.y >= a.x && a.y >= a.z {
                Vec2::new(if n.y >= 0.0 { p.x } else { -p.x }, p.z)
            } else if a.x >= a.z {
                Vec2::new(if n.x >= 0.0 { -p.z } else { p.z }, -p.y)
            } else {
                Vec2::new(if n.z >= 0.0 { p.x } else { -p.x }, -p.y)
            };
        }
    }
    remove_unused(mesh);
    weld(mesh, 1e-5);
}

// ---------------------------------------------------------------- the model as a whole

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Material,
    Mesh,
    Node,
    Animation,
    Socket,
}

pub fn has(file: &ModelFile, part: Part, name: &str) -> bool {
    match part {
        Part::Material => file.materials.contains_key(name),
        Part::Mesh => file.meshes.contains_key(name),
        Part::Node => file.find_node(name) >= 0,
        Part::Animation => file.animations.contains_key(name),
        Part::Socket => file.sockets.contains_key(name),
    }
}

/// `base` if it is free, else base2, base3...
pub fn unique_name(file: &ModelFile, part: Part, base: &str) -> String {
    let root = if base.is_empty() { "part" } else { base };
    if !has(file, part, root) {
        return root.to_string();
    }
    (2..).map(|n| format!("{root}{n}")).find(|name| !has(file, part, name)).unwrap()
}

fn rename_key<T>(map: &mut BTreeMap<String, T>, from: &str, to: &str) -> bool {
    if map.contains_key(to) {
        return false;
    }
    match map.remove(from) {
        Some(v) => {
            map.insert(to.to_string(), v);
            true
        }
        None => false,
    }
}

/// Renames a part and everything that points at it. false if `from` does not exist or `to` is empty or taken.
pub fn rename(file: &mut ModelFile, part: Part, from: &str, to: &str) -> bool {
    if to.is_empty() || from == to || !has(file, part, from) || has(file, part, to) {
        return false;
    }
    match part {
        Part::Material => {
            rename_key(&mut file.materials, from, to);
            for mesh in file.meshes.values_mut().filter(|m| m.material == from) {
                mesh.material = to.to_string();
            }
            true
        }
        Part::Mesh => {
            rename_key(&mut file.meshes, from, to);
            for node in file.nodes.iter_mut().filter(|n| n.mesh == from) {
                node.mesh = to.to_string();
            }
            true
        }
        Part::Node => {
            for node in file.nodes.iter_mut().filter(|n| n.name == from) {
                node.name = to.to_string();
            }
            for track in file.animations.values_mut().flat_map(|a| a.tracks.iter_mut()).filter(|t| t.node == from) {
                track.node = to.to_string();
            }
            for socket in file.sockets.values_mut().filter(|s| s.node == from) {
                socket.node = to.to_string();
            }
            true
        }
        Part::Animation => rename_key(&mut file.animations, from, to),
        Part::Socket => rename_key(&mut file.sockets, from, to),
    }
}

/// Removes a node and what points at it (its tracks and sockets); its children go to its parent, keeping
/// where they are when the scales allow it.
pub fn remove_node(file: &mut ModelFile, node: i32) {
    if node < 0 || node as usize >= file.nodes.len() {
        return;
    }
    let gone = file.nodes[node as usize].clone();
    for child in file.nodes.iter_mut().filter(|c| c.parent == node) {
        child.position = gone.position + gone.rotation * (gone.scale * child.position);
        child.rotation = (gone.rotation * child.rotation).normalized();
        child.scale = gone.scale * child.scale;
        child.parent = gone.parent;
    }
    file.nodes.remove(node as usize);
    for n in &mut file.nodes {
        if n.parent > node {
            n.parent -= 1;
        }
    }
    if !gone.name.is_empty() && file.find_node(&gone.name) < 0 {
        for a in file.animations.values_mut() {
            a.tracks.retain(|t| t.node != gone.name);
        }
        file.sockets.retain(|_, s| s.node != gone.name);
    }
}

/// Hangs `node` from `parent` (-1: a root), reordering nodes so parents stay first. false if `parent` is the
/// node or one of its children.
pub fn set_parent(file: &mut ModelFile, node: i32, parent: i32) -> bool {
    let count = file.nodes.len() as i32;
    if node < 0 || node >= count || parent < -1 || parent >= count {
        return false;
    }
    let mut p = parent;
    while p >= 0 {
        if p == node {
            return false;
        }
        let up = file.nodes[p as usize].parent;
        if up >= p {
            break; // already out of order: stop climbing
        }
        p = up;
    }
    file.nodes[node as usize].parent = parent;
    // Parents first, otherwise in the order they had.
    let mut order: Vec<usize> = Vec::new();
    let mut placed = vec![false; count as usize];
    while order.len() < count as usize {
        let next = (0..count as usize).find(|&i| {
            let p = file.nodes[i].parent;
            !placed[i] && (p < 0 || p >= count || placed[p as usize])
        });
        let Some(i) = next else { return false };
        placed[i] = true;
        order.push(i);
    }
    let mut place = vec![0i32; count as usize];
    for (k, &i) in order.iter().enumerate() {
        place[i] = k as i32;
    }
    let nodes: Vec<Node> = order
        .iter()
        .map(|&i| {
            let mut n = file.nodes[i].clone();
            if n.parent >= 0 && n.parent < count {
                n.parent = place[n.parent as usize];
            }
            n
        })
        .collect();
    file.nodes = nodes;
    true
}

/// Where every node is (in the model's space) at `seconds` into `animation` (empty: the rest pose), as
/// Model::pose would say, without making the model. Quiet about names that point nowhere.
pub fn pose(file: &ModelFile, animation: &str, seconds: f32) -> Vec<Mat4> {
    let data = file::build_model(file, Path::new(""), "model", false);
    let animation = if data.animations.contains_key(animation) { animation } else { "" };
    super::compute_pose(&data, animation, seconds)
}

fn find_track<'a>(a: &'a mut Animation, node: &str, property: Property) -> Option<&'a mut Track> {
    a.tracks.iter_mut().find(|t| t.node == node && t.property == property)
}

/// A node's position, rotation or scale in an animation at `seconds` (its rest value where it has no track).
pub fn value_at(file: &ModelFile, animation: &str, node: &str, property: Property, seconds: f32) -> Vec<f32> {
    let index = file.find_node(node);
    if index < 0 {
        return Vec::new();
    }
    let rest = &file.nodes[index as usize];
    let value = match property {
        Property::Position => vec![rest.position.x, rest.position.y, rest.position.z],
        Property::Rotation => vec![rest.rotation.x, rest.rotation.y, rest.rotation.z, rest.rotation.w],
        Property::Scale => vec![rest.scale.x, rest.scale.y, rest.scale.z],
    };
    let Some(a) = file.animations.get(animation) else { return value };
    let track = a.tracks.iter().filter(|t| t.node == node && t.property == property).last();
    let w = property.width();
    let Some(track) = track.filter(|t| !t.times.is_empty() && t.values.len() == t.times.len() * w) else { return value };
    let mut t = seconds;
    let length = a.length();
    if length > 0.0 {
        t = if a.looping { ((t % length) + length) % length } else { t.clamp(0.0, length) };
    }
    let times = &track.times;
    let (i0, i1, f) = if t <= times[0] {
        (0, 0, 0.0)
    } else if t >= *times.last().unwrap() {
        (times.len() - 1, times.len() - 1, 0.0)
    } else {
        let i1 = times.partition_point(|&x| x <= t);
        let i0 = i1 - 1;
        let span = times[i1] - times[i0];
        (i0, i1, if track.step || span <= 0.0 { 0.0 } else { (t - times[i0]) / span })
    };
    let (a0, a1) = (&track.values[i0 * w..], &track.values[i1 * w..]);
    if property == Property::Rotation {
        let q = Quat::slerp(Quat::new(a0[0], a0[1], a0[2], a0[3]).normalized(), Quat::new(a1[0], a1[1], a1[2], a1[3]).normalized(), f);
        return vec![q.x, q.y, q.z, q.w];
    }
    (0..3).map(|k| a0[k] + (a1[k] - a0[k]) * f).collect()
}

/// Sets a key (3 values, 4 for a rotation) at `seconds`, making the animation and its track if needed and
/// replacing a key at the same time. false if `values` has the wrong size.
pub fn set_key(file: &mut ModelFile, animation: &str, node: &str, property: Property, seconds: f32, values: &[f32]) -> bool {
    let w = property.width();
    if values.len() != w || node.is_empty() {
        return false;
    }
    let a = file.animations.entry(animation.to_string()).or_default();
    if find_track(a, node, property).is_none() {
        a.tracks.push(Track { node: node.to_string(), property, ..Default::default() });
    }
    let track = find_track(a, node, property).unwrap();
    if track.values.len() != track.times.len() * w {
        track.values.resize(track.times.len() * w, 0.0);
    }
    let k = track.times.partition_point(|&x| x < seconds - 1e-5);
    if k < track.times.len() && (track.times[k] - seconds).abs() <= 1e-5 {
        track.values[k * w..k * w + w].copy_from_slice(values);
    } else {
        track.times.insert(k, seconds);
        for (j, &v) in values.iter().enumerate() {
            track.values.insert(k * w + j, v);
        }
    }
    true
}

/// Removes the key at `seconds` (the track goes when it has none). false if there was none.
pub fn remove_key(file: &mut ModelFile, animation: &str, node: &str, property: Property, seconds: f32) -> bool {
    let Some(a) = file.animations.get_mut(animation) else { return false };
    let Some(position) = a.tracks.iter().position(|t| t.node == node && t.property == property) else { return false };
    let w = property.width();
    let track = &mut a.tracks[position];
    let Some(k) = track.times.iter().position(|&t| (t - seconds).abs() <= 1e-5) else { return false };
    track.times.remove(k);
    if track.values.len() >= (k + 1) * w {
        track.values.drain(k * w..(k + 1) * w);
    }
    if track.times.is_empty() {
        a.tracks.remove(position);
    }
    true
}

// ---------------------------------------------------------------- checks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// A mesh names a material that does not exist.
    MissingMaterial,
    /// A node names a mesh that does not exist.
    MissingMesh,
    /// A track or a socket names a node that does not exist.
    MissingNode,
    /// Two nodes with the same name.
    DuplicateNode,
    /// A node's parent comes after it (or does not exist).
    ParentAfterChild,
    /// A mesh without vertices.
    EmptyMesh,
    /// An index points at a vertex that does not exist, or indices is not a multiple of 3.
    BadIndex,
    /// A triangle with no area.
    DegenerateFace,
    /// A track without times, or with the wrong number of values.
    BadTrack,
    /// A track's times go back.
    TimesNotGrowing,
    /// No node draws it.
    UnusedMesh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub issue: Issue,
    /// Where: "mesh crate", "node lid", "animation open"...
    pub place: String,
}

/// What would be wrong, or warned about, when the model is drawn. Empty: all good.
pub fn check(file: &ModelFile) -> Vec<Problem> {
    let mut out = Vec::new();
    let problem = |issue, place: String| Problem { issue, place };
    let mut used = BTreeSet::new();
    for (key, mesh) in &file.meshes {
        let place = format!("mesh {key}");
        if !mesh.material.is_empty() && !file.materials.contains_key(&mesh.material) {
            out.push(problem(Issue::MissingMaterial, place.clone()));
        }
        if mesh.vertices.is_empty() {
            out.push(problem(Issue::EmptyMesh, place));
            continue;
        }
        let bad_count = if mesh.indices.is_empty() { mesh.vertices.len() % 3 != 0 } else { mesh.indices.len() % 3 != 0 };
        if bad_count || mesh.indices.iter().any(|&i| i as usize >= mesh.vertices.len()) {
            out.push(problem(Issue::BadIndex, place.clone()));
        }
        if (0..face_count(mesh) as u32).any(|f| face_exists(mesh, f) && face_normal(mesh, f) == Vec3::ZERO) {
            out.push(problem(Issue::DegenerateFace, place));
        }
    }
    let mut names = BTreeSet::new();
    for (i, n) in file.nodes.iter().enumerate() {
        let place = format!("node {}", n.name);
        if !n.mesh.is_empty() {
            used.insert(n.mesh.clone());
            if !file.meshes.contains_key(&n.mesh) {
                out.push(problem(Issue::MissingMesh, place.clone()));
            }
        }
        if n.parent >= i as i32 || n.parent < -1 {
            out.push(problem(Issue::ParentAfterChild, place.clone()));
        }
        if !n.name.is_empty() && !names.insert(n.name.clone()) {
            out.push(problem(Issue::DuplicateNode, place));
        }
    }
    if !file.nodes.is_empty() {
        for key in file.meshes.keys() {
            if !used.contains(key) {
                out.push(problem(Issue::UnusedMesh, format!("mesh {key}")));
            }
        }
    }
    for (key, a) in &file.animations {
        for t in &a.tracks {
            let place = format!("animation {key} {}", t.node);
            if file.find_node(&t.node) < 0 {
                out.push(problem(Issue::MissingNode, place.clone()));
            }
            if t.times.is_empty() || t.values.len() != t.times.len() * t.property.width() {
                out.push(problem(Issue::BadTrack, place.clone()));
            }
            if t.times.windows(2).any(|w| w[1] < w[0]) {
                out.push(problem(Issue::TimesNotGrowing, place));
            }
        }
    }
    for (key, s) in &file.sockets {
        if file.find_node(&s.node) < 0 {
            out.push(problem(Issue::MissingNode, format!("socket {key}")));
        }
    }
    out
}
