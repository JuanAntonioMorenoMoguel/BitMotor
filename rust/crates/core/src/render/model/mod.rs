//! Simple 3D (feature "3d"): low-poly models with colours per vertex or a texture, lit by a sun, an ambient
//! light and point lights, drawn under the 2D World layer (sprites, text and UI go on top). Right-handed, +Y up,
//! 1 unit = 1 metre; a model looks down -Z.
//!     let robot = Model::load("models/robot.bitmodel");               // made with BitModel
//!     let floor = Mesh::plane(vec2(20.0, 20.0));
//!     model::set_camera(Camera3D { position: vec3(0.0, 4.0, 8.0), target: vec3(0.0, 1.0, 0.0), ..Default::default() });
//!     model::draw(&Model3D { source: Model::from_mesh(&floor, Material::default()), tint: colors::SLATE, ..Default::default() });
//!     model::draw(&Model3D { source: robot.clone(), position: spot, animation: "walk".into(), time: walk_time, ..Default::default() });
//!     model::draw_light(PointLight3D { position: torch, radius: 6.0, color: colors::AMBER, ..Default::default() });
//!     if robot.animation("walk").fired("step", last_time, walk_time) { play_step(); }
//! The format of .bitmodel files is in docs/BitModel.md.

pub mod file;
pub mod gltf;
pub mod modeling;
pub mod obj;
pub(crate) mod renderer3d;

pub use file::{ModelFile, Property};

use super::texture::Texture;
use crate::colors::{self, Color};
use crate::math::{Mat4, Quat, Rect, Vec2, Vec3, Vec4, PI};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex3D {
    pub position: Vec3,
    /// All zero in every vertex: Mesh::new makes flat normals.
    pub normal: Vec3,
    /// (0, 0) at the top left of the texture.
    pub uv: Vec2,
    pub tint: Color,
}

impl Default for Vertex3D {
    fn default() -> Self {
        Self { position: Vec3::ZERO, normal: Vec3::ZERO, uv: Vec2::ZERO, tint: colors::WHITE }
    }
}

impl Vertex3D {
    pub fn new(position: Vec3, normal: Vec3, uv: Vec2) -> Self {
        Self { position, normal, uv, tint: colors::WHITE }
    }
    pub(crate) fn floats(&self) -> [f32; 12] {
        let (p, n, u, t) = (self.position, self.normal, self.uv, self.tint);
        [p.x, p.y, p.z, n.x, n.y, n.z, u.x, u.y, t.r, t.g, t.b, t.a]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Multiplies the texture and the vertex colours.
    pub tint: Color,
    pub image: Texture,
    /// 0: lit as usual. Adds its colour times 1.5 x emission on top of the light, so it glows in the dark.
    pub emission: f32,
    /// Ignores the light: shown with its own colour.
    pub unlit: bool,
    /// Physically based look (metal/roughness, as glTF). Metallic 0 and roughness 1 without maps: matte.
    pub metallic: f32,
    pub roughness: f32,
    /// Tangent-space normal map (OpenGL convention, green up), bent by normal_scale.
    pub normal_map: Texture,
    pub normal_scale: f32,
    /// Green: roughness, blue: metal; they multiply roughness and metallic.
    pub metal_rough_map: Texture,
    /// Red: how much ambient light reaches each point.
    pub occlusion_map: Texture,
    pub occlusion_strength: f32,
    /// Its colour glows (times emission) instead of the base colour.
    pub emission_map: Texture,
    /// Above 0: pixels whose alpha is below it are cut out and the rest is opaque.
    pub alpha_cutoff: f32,
    /// Both sides of each triangle are drawn.
    pub double_sided: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            tint: colors::WHITE,
            image: Texture::NONE,
            emission: 0.0,
            unlit: false,
            metallic: 0.0,
            roughness: 1.0,
            normal_map: Texture::NONE,
            normal_scale: 1.0,
            metal_rough_map: Texture::NONE,
            occlusion_map: Texture::NONE,
            occlusion_strength: 1.0,
            emission_map: Texture::NONE,
            alpha_cutoff: 0.0,
            double_sided: false,
        }
    }
}

// ---------------------------------------------------------------- meshes

pub(crate) struct MeshData {
    pub vertices: Vec<Vertex3D>,
    pub indices: Vec<u32>,
    pub min: Vec3,
    pub max: Vec3,
    /// On the GPU once it has been drawn.
    pub gpu: RefCell<Option<(wgpu::Buffer, wgpu::Buffer)>>,
}

fn bounds(vertices: &[Vertex3D]) -> (Vec3, Vec3) {
    let first = vertices.first().map_or(Vec3::ZERO, |v| v.position);
    vertices.iter().fold((first, first), |(lo, hi), v| {
        let p = v.position;
        (Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z)), Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z)))
    })
}

fn finish_mesh(mut vertices: Vec<Vertex3D>, mut indices: Vec<u32>) -> MeshData {
    // No indices: the vertices three by three.
    if indices.is_empty() {
        indices = (0..(vertices.len() / 3 * 3) as u32).collect();
    }
    indices.retain(|&i| (i as usize) < vertices.len());
    indices.truncate(indices.len() / 3 * 3);
    // No normals at all: flat ones, so every triangle gets its own vertices.
    if vertices.iter().all(|v| v.normal == Vec3::ZERO) && !indices.is_empty() {
        let mut flat = Vec::with_capacity(indices.len());
        for t in indices.chunks_exact(3) {
            let (mut a, mut b, mut c) = (vertices[t[0] as usize], vertices[t[1] as usize], vertices[t[2] as usize]);
            let n = (b.position - a.position).cross(c.position - a.position).normalize();
            a.normal = n;
            b.normal = n;
            c.normal = n;
            flat.extend([a, b, c]);
        }
        vertices = flat;
        indices = (0..vertices.len() as u32).collect();
    }
    let (min, max) = bounds(&vertices);
    MeshData { vertices, indices, min, max, gpu: RefCell::new(None) }
}

/// Triangles on the GPU (uploaded the first time they are drawn).
#[derive(Clone, Default)]
pub struct Mesh(pub(crate) Option<Rc<MeshData>>);

impl std::fmt::Debug for Mesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mesh({} vertices)", self.vertices().len())
    }
}

impl PartialEq for Mesh {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Mesh {
    /// Three indices per triangle, counter-clockwise seen from outside. No indices: the vertices three by
    /// three. Vertices whose normals are all zero get flat normals (one per face).
    pub fn new(vertices: Vec<Vertex3D>, indices: Vec<u32>) -> Mesh {
        Mesh(Some(Rc::new(finish_mesh(vertices, indices))))
    }

    /// Centred on the origin.
    pub fn cube(size: Vec3) -> Mesh {
        let h = size * 0.5;
        let mut v = Vec::new();
        let mut idx = Vec::new();
        let v3 = Vec3::new;
        let faces = [
            [v3(1.0, 0.0, 0.0), v3(0.0, 0.0, -1.0), v3(0.0, 1.0, 0.0)],
            [v3(-1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0), v3(0.0, 1.0, 0.0)],
            [v3(0.0, 1.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 0.0, -1.0)],
            [v3(0.0, -1.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0)],
            [v3(0.0, 0.0, 1.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)],
            [v3(0.0, 0.0, -1.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)],
        ];
        for [n, u, w] in faces {
            let base = v.len() as u32;
            for c in [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0)] {
                v.push(Vertex3D::new((n + u * c.x + w * c.y) * h, n, Vec2::new((c.x + 1.0) * 0.5, (1.0 - c.y) * 0.5)));
            }
            idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        Mesh::new(v, idx)
    }

    pub fn sphere(radius: f32, segments: i32) -> Mesh {
        let segments = segments.max(3);
        let rings = (segments / 2).max(2);
        let mut v = Vec::new();
        let mut idx = Vec::new();
        for r in 0..=rings {
            let phi = PI * r as f32 / rings as f32;
            for s in 0..=segments {
                let theta = 2.0 * PI * s as f32 / segments as f32;
                let n = Vec3::new(phi.sin() * theta.sin(), phi.cos(), phi.sin() * theta.cos());
                v.push(Vertex3D::new(n * radius, n, Vec2::new(s as f32 / segments as f32, r as f32 / rings as f32)));
            }
        }
        let row = (segments + 1) as u32;
        for r in 0..rings as u32 {
            for s in 0..segments as u32 {
                let a = r * row + s;
                let b = a + row;
                idx.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        Mesh::new(v, idx)
    }

    /// Lying flat (facing +Y).
    pub fn plane(size: Vec2) -> Mesh {
        let (x, z) = (size.x * 0.5, size.y * 0.5);
        let up = Vec3::new(0.0, 1.0, 0.0);
        let v = vec![
            Vertex3D::new(Vec3::new(-x, 0.0, z), up, Vec2::new(0.0, 1.0)),
            Vertex3D::new(Vec3::new(x, 0.0, z), up, Vec2::new(1.0, 1.0)),
            Vertex3D::new(Vec3::new(x, 0.0, -z), up, Vec2::new(1.0, 0.0)),
            Vertex3D::new(Vec3::new(-x, 0.0, -z), up, Vec2::new(0.0, 0.0)),
        ];
        Mesh::new(v, vec![0, 1, 2, 0, 2, 3])
    }

    /// Standing on Y, from -height/2 to +height/2.
    pub fn cylinder(radius: f32, height: f32, segments: i32) -> Mesh {
        let segments = segments.max(3);
        let h = height * 0.5;
        let mut v = Vec::new();
        let mut idx = Vec::new();
        for s in 0..=segments {
            let theta = 2.0 * PI * s as f32 / segments as f32;
            let n = Vec3::new(theta.sin(), 0.0, theta.cos());
            let u = s as f32 / segments as f32;
            v.push(Vertex3D::new(Vec3::new(n.x * radius, -h, n.z * radius), n, Vec2::new(u, 1.0)));
            v.push(Vertex3D::new(Vec3::new(n.x * radius, h, n.z * radius), n, Vec2::new(u, 0.0)));
        }
        for s in 0..segments as u32 {
            let a = s * 2;
            idx.extend([a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
        for cap in 0..2 {
            let y = if cap == 1 { h } else { -h };
            let n = Vec3::new(0.0, if cap == 1 { 1.0 } else { -1.0 }, 0.0);
            let centre = v.len() as u32;
            v.push(Vertex3D::new(Vec3::new(0.0, y, 0.0), n, Vec2::new(0.5, 0.5)));
            for s in 0..=segments {
                let theta = 2.0 * PI * s as f32 / segments as f32;
                v.push(Vertex3D::new(
                    Vec3::new(theta.sin() * radius, y, theta.cos() * radius),
                    n,
                    Vec2::new(0.5 + theta.sin() * 0.5, 0.5 + theta.cos() * 0.5),
                ));
            }
            for s in 0..segments as u32 {
                if cap == 1 {
                    idx.extend([centre, centre + 1 + s, centre + 2 + s]);
                } else {
                    idx.extend([centre, centre + 2 + s, centre + 1 + s]);
                }
            }
        }
        Mesh::new(v, idx)
    }

    pub fn vertices(&self) -> &[Vertex3D] {
        self.0.as_ref().map_or(&[], |d| &d.vertices)
    }
    pub fn indices(&self) -> &[u32] {
        self.0.as_ref().map_or(&[], |d| &d.indices)
    }
    /// The box around it: lowest and highest corner.
    pub fn min(&self) -> Vec3 {
        self.0.as_ref().map_or(Vec3::ZERO, |d| d.min)
    }
    pub fn max(&self) -> Vec3 {
        self.0.as_ref().map_or(Vec3::ZERO, |d| d.max)
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

// ---------------------------------------------------------------- models

#[derive(Clone, Debug, Default)]
pub(crate) struct ModelNode {
    pub name: String,
    pub parent: i32,
    /// Index into ModelData::meshes, -1 for none.
    pub mesh: i32,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Clone, Default)]
pub(crate) struct ModelPart {
    pub geometry: Mesh,
    pub look: Material,
}

#[derive(Clone, Debug)]
pub(crate) struct ModelTrack {
    pub node: i32,
    pub property: Property,
    pub step: bool,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ModelAnimationData {
    pub duration: f32,
    pub looping: bool,
    pub tracks: Vec<ModelTrack>,
    pub events: Vec<(String, f32)>,
}

#[derive(Clone, Debug)]
pub(crate) struct ModelSocket {
    pub node: i32,
    pub position: Vec3,
    pub rotation: Quat,
}

#[derive(Default)]
pub(crate) struct ModelData {
    pub meshes: Vec<ModelPart>,
    /// Parents before their children.
    pub nodes: Vec<ModelNode>,
    pub animations: BTreeMap<String, ModelAnimationData>,
    pub sockets: BTreeMap<String, ModelSocket>,
}

/// One animation of a model, as authored: it keeps no time of its own (pass it the time in Model3D).
#[derive(Clone, Debug, Default)]
pub struct ModelAnimation {
    seconds: f32,
    looping: bool,
    valid: bool,
    events: Vec<(String, f32)>,
}

impl ModelAnimation {
    pub fn duration(&self) -> f32 {
        self.seconds
    }
    pub fn loops(&self) -> bool {
        self.looping
    }
    pub fn is_some(&self) -> bool {
        self.valid
    }
    /// True if `event` happens between `from` (included) and `to` (excluded): call it each update with the
    /// previous and the current time so it fires exactly once per pass.
    pub fn fired(&self, event: &str, from: f32, to: f32) -> bool {
        if to <= from {
            return false;
        }
        self.events.iter().filter(|(name, _)| name == event).any(|&(_, time)| {
            if self.looping && self.seconds > 0.0 {
                let k = ((from - time) / self.seconds).ceil();
                time + k * self.seconds < to
            } else {
                time >= from && time < to
            }
        })
    }
}

/// Meshes with materials in a tree of nodes, their animations and sockets: a .bitmodel file.
#[derive(Clone, Default)]
pub struct Model(pub(crate) Option<Rc<ModelData>>);

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Model({} nodes)", self.0.as_ref().map_or(0, |d| d.nodes.len()))
    }
}

fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}

/// The value of a track at `t` (seconds inside the animation).
fn sample(track: &ModelTrack, t: f32, node: &mut ModelNode) {
    let count = track.times.len();
    let width = if track.property == Property::Rotation { 4 } else { 3 };
    if count == 0 || track.values.len() < count * width {
        return;
    }
    let (a, b, f) = if t <= track.times[0] {
        (0, 0, 0.0)
    } else if t >= track.times[count - 1] {
        (count - 1, count - 1, 0.0)
    } else {
        let b = track.times.partition_point(|&x| x <= t);
        let a = b - 1;
        let span = track.times[b] - track.times[a];
        (a, b, if track.step || span <= 0.0 { 0.0 } else { (t - track.times[a]) / span })
    };
    let va = &track.values[a * width..];
    let vb = &track.values[b * width..];
    match track.property {
        Property::Position => node.position = lerp3(Vec3::new(va[0], va[1], va[2]), Vec3::new(vb[0], vb[1], vb[2]), f),
        Property::Scale => node.scale = lerp3(Vec3::new(va[0], va[1], va[2]), Vec3::new(vb[0], vb[1], vb[2]), f),
        Property::Rotation => {
            node.rotation = Quat::slerp(Quat::new(va[0], va[1], va[2], va[3]), Quat::new(vb[0], vb[1], vb[2], vb[3]), f)
        }
    }
}

/// Where every node is at `seconds` into `animation`.
pub(crate) fn compute_pose(data: &ModelData, animation: &str, seconds: f32) -> Vec<Mat4> {
    let mut nodes = data.nodes.clone();
    if !animation.is_empty() {
        match data.animations.get(animation) {
            None => crate::warn!("Model: no animation '{animation}'"),
            Some(a) => {
                let mut t = seconds;
                if a.duration > 0.0 {
                    t = if a.looping { ((t % a.duration) + a.duration) % a.duration } else { t.clamp(0.0, a.duration) };
                }
                for track in &a.tracks {
                    if track.node >= 0 && (track.node as usize) < nodes.len() {
                        sample(track, t, &mut nodes[track.node as usize]);
                    }
                }
            }
        }
    }
    let mut world: Vec<Mat4> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let local = Mat4::transform(n.position, n.rotation, n.scale);
        let placed = if n.parent >= 0 && (n.parent as usize) < i { world[n.parent as usize] * local } else { local };
        world.push(placed);
    }
    world
}

impl Model {
    /// A .bitmodel (relative paths: files::asset_path). Empty (and a log error) if it cannot be read.
    pub fn load(path: impl AsRef<Path>) -> Model {
        let path = path.as_ref();
        let full = if path.is_relative() { crate::files::asset_path(path) } else { path.to_path_buf() };
        let Some(text) = crate::files::read(&full) else {
            crate::error!("Cannot read the model {}", full.display());
            return Model::default();
        };
        Self::parse(&text, full.parent().unwrap_or(Path::new("")), &path.to_string_lossy())
    }

    /// From the text of a .bitmodel; textures are looked for in `folder`. `name` is for the log.
    pub fn parse(json: &str, folder: &Path, name: &str) -> Model {
        match ModelFile::parse(json, name) {
            Some(file) => Self::from_file(&file, folder, name),
            None => Model::default(),
        }
    }

    /// A ModelFile ready to draw; textures are looked for in `folder`. Names that point nowhere are warned
    /// about and left out.
    pub fn from_file(file: &ModelFile, folder: &Path, name: &str) -> Model {
        Model(Some(Rc::new(file::build_model(file, folder, name, true))))
    }

    /// One mesh as a model with a single node.
    pub fn from_mesh(mesh: &Mesh, material: Material) -> Model {
        let node = ModelNode { mesh: 0, parent: -1, scale: Vec3::splat(1.0), ..Default::default() };
        Model(Some(Rc::new(ModelData {
            meshes: vec![ModelPart { geometry: mesh.clone(), look: material }],
            nodes: vec![node],
            ..Default::default()
        })))
    }

    pub fn animation(&self, name: &str) -> ModelAnimation {
        let Some(a) = self.0.as_ref().and_then(|d| d.animations.get(name)) else { return ModelAnimation::default() };
        ModelAnimation { seconds: a.duration, looping: a.looping, valid: true, events: a.events.clone() }
    }
    pub fn animations(&self) -> Vec<String> {
        self.0.as_ref().map_or_else(Vec::new, |d| d.animations.keys().cloned().collect())
    }
    pub fn nodes(&self) -> Vec<String> {
        self.0.as_ref().map_or_else(Vec::new, |d| d.nodes.iter().map(|n| n.name.clone()).collect())
    }
    /// Where every node is (in the model's space) at `seconds` into `animation` (empty: the rest pose).
    pub fn pose(&self, animation: &str, seconds: f32) -> Vec<Mat4> {
        self.0.as_ref().map_or_else(Vec::new, |d| compute_pose(d, animation, seconds))
    }
    /// Where a socket is, in the model's space, for that animation and time. None if it does not exist.
    pub fn socket(&self, name: &str, animation: &str, seconds: f32) -> Option<Mat4> {
        let d = self.0.as_ref()?;
        let s = d.sockets.get(name)?;
        let pose = compute_pose(d, animation, seconds);
        Some(pose[s.node as usize] * Mat4::transform(s.position, s.rotation, Vec3::splat(1.0)))
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

// ---------------------------------------------------------------- what is drawn

/// A model to draw this frame.
#[derive(Clone, Debug)]
pub struct Model3D {
    pub source: Model,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    /// Multiplies every material's colour.
    pub tint: Color,
    /// The animation and how far into it (seconds). Empty: the rest pose.
    pub animation: String,
    pub time: f32,
}

impl Default for Model3D {
    fn default() -> Self {
        Self {
            source: Model::default(),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(1.0),
            tint: colors::WHITE,
            animation: String::new(),
            time: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3D {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    /// Degrees from the top of the screen to the bottom.
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    /// Orthographic: no perspective, `height` units fit from top to bottom.
    pub orthographic: bool,
    pub height: f32,
    /// Where on the logical screen the 3D is drawn. Empty: the whole screen.
    pub viewport: Rect,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 2.0, 6.0),
            target: Vec3::ZERO,
            up: Vec3::new(0.0, 1.0, 0.0),
            fov: 60.0,
            near: 0.1,
            far: 200.0,
            orthographic: false,
            height: 10.0,
            viewport: Rect::default(),
        }
    }
}

impl Camera3D {
    /// The viewport, or the whole logical screen when it is empty.
    pub fn area(&self) -> Rect {
        if self.viewport.width > 0.0 && self.viewport.height > 0.0 {
            return self.viewport;
        }
        let size = crate::screen::size();
        Rect::new(0.0, 0.0, size.x, size.y)
    }
    pub fn view(&self) -> Mat4 {
        Mat4::look_at(self.position, self.target, self.up)
    }
    pub fn projection(&self, aspect: f32) -> Mat4 {
        if self.orthographic {
            let h = self.height * 0.5;
            let w = h * aspect;
            return Mat4::ortho(-w, w, -h, h, -self.near, -self.far);
        }
        Mat4::perspective(self.fov * PI / 180.0, aspect, self.near, self.far)
    }
    /// Projection * view for the shape of area().
    pub fn view_projection(&self) -> Mat4 {
        let area = self.area();
        let aspect = if area.height > 0.0 { area.width / area.height } else { 1.0 };
        self.projection(aspect) * self.view()
    }
    /// Where a point of the world is on the logical screen. None if it is behind the camera.
    pub fn to_screen(&self, world: Vec3) -> Option<Vec2> {
        let clip = self.view_projection() * Vec4::new(world.x, world.y, world.z, 1.0);
        if clip.w <= 1e-6 {
            return None;
        }
        let ndc = Vec2::new(clip.x / clip.w, clip.y / clip.w);
        let area = self.area();
        Some(Vec2::new(area.x + (ndc.x + 1.0) * 0.5 * area.width, area.y + (1.0 - ndc.y) * 0.5 * area.height))
    }
    fn under(&self, screen: Vec2) -> (Vec3, Vec3) {
        let area = self.area();
        if area.width <= 0.0 || area.height <= 0.0 {
            return (self.position, self.target);
        }
        let ndc = Vec2::new((screen.x - area.x) / area.width * 2.0 - 1.0, 1.0 - (screen.y - area.y) / area.height * 2.0);
        let inverse = self.view_projection().inverse();
        (inverse.transform_point(Vec3::new(ndc.x, ndc.y, 0.0)), inverse.transform_point(Vec3::new(ndc.x, ndc.y, 1.0)))
    }
    /// The direction from the camera through a point of the logical screen (for picking).
    pub fn ray(&self, screen: Vec2) -> Vec3 {
        let (near, far) = self.under(screen);
        let d = far - near;
        if d.length_squared() > 0.0 { d.normalize() } else { (self.target - self.position).normalize() }
    }
    /// Where the ray through `screen` starts: the camera, or on the near plane for an orthographic one.
    pub fn ray_origin(&self, screen: Vec2) -> Vec3 {
        if self.orthographic { self.under(screen).0 } else { self.position }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight3D {
    pub position: Vec3,
    /// Reach in units: full at the centre, nothing at the edge.
    pub radius: f32,
    pub color: Color,
    pub intensity: f32,
}

impl Default for PointLight3D {
    fn default() -> Self {
        Self { position: Vec3::new(0.0, 2.0, 0.0), radius: 5.0, color: colors::WHITE, intensity: 1.0 }
    }
}

/// A line in the 3D world, `width` logical pixels wide whatever its distance. Hidden behind models unless on_top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line3D {
    pub from: Vec3,
    pub to: Vec3,
    pub color: Color,
    pub width: f32,
    pub on_top: bool,
}

impl Default for Line3D {
    fn default() -> Self {
        Self { from: Vec3::ZERO, to: Vec3::ZERO, color: colors::WHITE, width: 1.0, on_top: false }
    }
}

/// A square dot in the 3D world, `size` logical pixels across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point3D {
    pub position: Vec3,
    pub color: Color,
    pub size: f32,
    pub on_top: bool,
}

impl Default for Point3D {
    fn default() -> Self {
        Self { position: Vec3::ZERO, color: colors::WHITE, size: 5.0, on_top: false }
    }
}

/// What model::draw queues for the frame: one mesh with its place.
#[derive(Clone)]
pub(crate) struct ModelDraw {
    pub geometry: Rc<MeshData>,
    pub look: Material,
    pub world: Mat4,
    pub tint: Color,
}

pub(crate) struct State {
    pub queue: Vec<ModelDraw>,
    pub lights: Vec<PointLight3D>,
    pub lines: Vec<Line3D>,
    pub points: Vec<Point3D>,
    pub camera: Camera3D,
    pub sun_direction: Vec3,
    pub sun_color: Color,
    pub sun_intensity: f32,
    pub ambient: Color,
}

thread_local! {
    pub(crate) static STATE: RefCell<State> = RefCell::new(State {
        queue: Vec::new(),
        lights: Vec::new(),
        lines: Vec::new(),
        points: Vec::new(),
        camera: Camera3D::default(),
        sun_direction: Vec3::new(-0.4, -1.0, -0.3).normalize(),
        sun_color: colors::WHITE,
        sun_intensity: 0.9,
        ambient: Color::new(0.32, 0.34, 0.4, 1.0),
    });
}

/// The start of a frame (and screen::clear): nothing queued.
pub(crate) fn reset() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.queue.clear();
        s.lights.clear();
        s.lines.clear();
        s.points.clear();
    });
}

pub fn set_camera(camera: Camera3D) {
    STATE.with(|s| s.borrow_mut().camera = camera);
}
pub fn current_camera() -> Camera3D {
    STATE.with(|s| s.borrow().camera)
}

/// Queues a model for this frame.
pub fn draw(model: &Model3D) {
    let Some(data) = &model.source.0 else { return };
    let pose = compute_pose(data, &model.animation, model.time);
    let placed = Mat4::transform(model.position, model.rotation, model.scale);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        for (i, node) in data.nodes.iter().enumerate() {
            if node.mesh < 0 || node.mesh as usize >= data.meshes.len() {
                continue;
            }
            let part = &data.meshes[node.mesh as usize];
            let Some(geometry) = &part.geometry.0 else { continue };
            s.queue.push(ModelDraw { geometry: geometry.clone(), look: part.look.clone(), world: placed * pose[i], tint: model.tint });
        }
    });
}

/// Lights the models of this frame (up to 8 per model: the closest ones).
pub fn draw_light(light: PointLight3D) {
    STATE.with(|s| s.borrow_mut().lights.push(light));
}
/// Drawn with the models, unlit, with the camera of the end of the frame.
pub fn draw_line(line: Line3D) {
    STATE.with(|s| s.borrow_mut().lines.push(line));
}
pub fn draw_point(point: Point3D) {
    STATE.with(|s| s.borrow_mut().points.push(point));
}

/// The light of the 3D world: a sun (a direction) and an ambient light. lighting::set_stepped bands it too.
pub mod lighting3d {
    use super::*;

    /// `direction`: where the sun's light travels.
    pub fn set_sun(direction: Vec3, color: Color, intensity: f32) {
        let d = direction.normalize();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.sun_direction = if d.length() > 0.0 { d } else { Vec3::new(0.0, -1.0, 0.0) };
            s.sun_color = color;
            s.sun_intensity = intensity;
        });
    }
    pub fn sun_direction() -> Vec3 {
        STATE.with(|s| s.borrow().sun_direction)
    }
    /// Its colour times its intensity.
    pub fn sun_color() -> Color {
        STATE.with(|s| {
            let s = s.borrow();
            Color::new(s.sun_color.r * s.sun_intensity, s.sun_color.g * s.sun_intensity, s.sun_color.b * s.sun_intensity, 1.0)
        })
    }
    pub fn set_ambient(ambient: Color) {
        STATE.with(|s| s.borrow_mut().ambient = ambient);
    }
    pub fn ambient() -> Color {
        STATE.with(|s| s.borrow().ambient)
    }
}

/// The frame's Line3D and Point3D as camera-facing quads for `camera` (None when there are none).
pub(crate) fn overlay_mesh(camera: &Camera3D, lines: &[Line3D], points: &[Point3D]) -> Option<MeshData> {
    if lines.is_empty() && points.is_empty() {
        return None;
    }
    let area = camera.area();
    if area.height <= 0.0 {
        return None;
    }
    let eye = camera.position;
    let forward = camera.target - camera.position;
    let forward = if forward.length_squared() > 0.0 { forward.normalize() } else { Vec3::new(0.0, 0.0, -1.0) };
    let right = forward.cross(camera.up);
    let right = if right.length_squared() > 0.0 { right.normalize() } else { Vec3::new(1.0, 0.0, 0.0) };
    let up = right.cross(forward);
    let tan_half = (camera.fov * PI / 360.0).tan();
    let depth = |p: Vec3| (p - eye).dot(forward);
    let pixel = |p: Vec3| {
        if camera.orthographic { camera.height / area.height } else { 2.0 * depth(p).max(camera.near) * tan_half / area.height }
    };
    let pull = |p: Vec3, on_top: bool| {
        let d = depth(p);
        if d <= camera.near {
            return p;
        }
        let target = if on_top { camera.near * 1.5 } else { d * 0.998 };
        if camera.orthographic { p - forward * (d - target) } else { eye + (p - eye) * (target / d) }
    };
    let facing = |p: Vec3| if camera.orthographic { forward * -1.0 } else { eye - p };
    let mut vertices: Vec<Vertex3D> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Color| {
        let base = vertices.len() as u32;
        let n = (b - a).cross(c - a);
        let flip = n.dot(facing(a)) < 0.0;
        let normal = facing(a);
        let normal = if normal.length_squared() > 0.0 { normal.normalize() } else { Vec3::new(0.0, 1.0, 0.0) };
        for p in [a, b, c, d] {
            vertices.push(Vertex3D { position: p, normal, uv: Vec2::ZERO, tint: color });
        }
        if flip {
            indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
        } else {
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    };
    for line in lines {
        if depth(line.from) <= camera.near && depth(line.to) <= camera.near {
            continue;
        }
        let (a, b) = (pull(line.from, line.on_top), pull(line.to, line.on_top));
        let dir = b - a;
        let side = |p: Vec3| {
            let s = dir.cross(facing(p));
            if s.length_squared() > 0.0 { s.normalize() * (pixel(p) * line.width * 0.5) } else { Vec3::ZERO }
        };
        let (sa, sb) = (side(a), side(b));
        if sa == Vec3::ZERO && sb == Vec3::ZERO {
            continue;
        }
        quad(a - sa, a + sa, b + sb, b - sb, line.color);
    }
    for point in points {
        if depth(point.position) <= camera.near {
            continue;
        }
        let p = pull(point.position, point.on_top);
        let h = pixel(p) * point.size * 0.5;
        let (r, u) = (right * h, up * h);
        quad(p - r - u, p + r - u, p + r + u, p - r + u, point.color);
    }
    if indices.is_empty() {
        return None;
    }
    let (min, max) = bounds(&vertices);
    Some(MeshData { vertices, indices, min, max, gpu: RefCell::new(None) })
}

/// Queues the frame's lines and points as one unlit model (before the models go to the GPU).
pub(crate) fn queue_overlay() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(mesh) = overlay_mesh(&s.camera, &s.lines, &s.points) else { return };
        let look = Material { unlit: true, ..Default::default() };
        s.queue.push(ModelDraw { geometry: Rc::new(mesh), look, world: Mat4::IDENTITY, tint: colors::WHITE });
    });
}
#[cfg(test)]
mod tests;
