//! Ported from tests/Render/ModelTests.cpp and ModelingTests.cpp.

use super::file::{Mesh as FileMesh, ModelFile, Node, Property, Socket};
use super::modeling::{self as m, Issue, Part};
use super::*;
use crate::colors;
use crate::math::{Mat4, Quat, Vec2, Vec3, PI};
use crate::render::texture::Filter;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn near(a: f32, b: f32, e: f32) {
    assert!((a - b).abs() <= e, "{a} != {b} (±{e})");
}

fn check_vec(a: Vec3, b: Vec3) {
    check_vec_e(a, b, 1e-4);
}

fn check_vec_e(a: Vec3, b: Vec3, e: f32) {
    assert!((a.x - b.x).abs() <= e && (a.y - b.y).abs() <= e && (a.z - b.z).abs() <= e, "{a:?} != {b:?}");
}

fn position_of(m: &Mat4) -> Vec3 {
    Vec3::new(m.m[12], m.m[13], m.m[14])
}

fn vtx(x: f32, y: f32, z: f32) -> Vertex3D {
    Vertex3D::new(Vec3::new(x, y, z), Vec3::ZERO, Vec2::ZERO)
}

/// Every triangle of a closed mesh centred on the origin faces away from it.
fn live_faces_out(mesh: &super::Mesh) -> bool {
    let v = mesh.vertices();
    mesh.indices().chunks_exact(3).all(|t| {
        let (a, b, c) = (v[t[0] as usize].position, v[t[1] as usize].position, v[t[2] as usize].position);
        let n = (b - a).cross(c - a);
        n.length_squared() < 1e-12 || n.dot((a + b + c) / 3.0) >= 0.0
    })
}

const CRATE: &str = r#"{
  "Format": "bitmodel", "Version": 1,
  "Materials": {"wood": {"Color": [0.5, 0.25, 0.1, 1], "Emission": 0.5}},
  "Meshes": {
    "tri": {"Material": "wood", "Positions": [0, 0, 0, 1, 0, 0, 0, 1, 0]},
    "quad": {"Positions": [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0], "Colors": [1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1],
             "Indices": [0, 1, 2, 0, 2, 3]}
  },
  "Nodes": [
    {"Name": "root", "Position": [0, 1, 0]},
    {"Name": "lid", "Parent": 0, "Mesh": "tri", "Position": [2, 0, 0]},
    {"Name": "plate", "Mesh": "quad", "Scale": [2, 2, 2]}
  ],
  "Animations": {
    "open": {"Loop": false, "Tracks": [
      {"Node": "lid", "Property": "Position", "Times": [0, 1], "Values": [2, 0, 0, 4, 0, 0]},
      {"Node": "root", "Property": "Rotation", "Interpolation": "Step", "Times": [0, 0.5],
       "Values": [0, 0, 0, 1, 0, 0.7071068, 0, 0.7071068]}
    ], "Events": {"creak": [0.25]}},
    "spin": {"Duration": 2, "Tracks": [{"Node": "lid", "Property": "Scale", "Times": [0, 1], "Values": [1, 1, 1, 3, 3, 3]}],
             "Events": {"tick": [0.5]}}
  },
  "Sockets": {"handle": {"Node": "lid", "Position": [0, 1, 0]}}
}"#;

fn parse(json: &str) -> Model {
    Model::parse(json, Path::new(""), "model")
}

#[test]
fn mesh_primitives_are_closed_and_face_out() {
    let cube = super::Mesh::cube(Vec3::splat(2.0));
    assert_eq!(cube.vertices().len(), 24);
    assert_eq!(cube.indices().len(), 36);
    assert!(live_faces_out(&cube));
    check_vec(cube.min(), Vec3::splat(-1.0));
    check_vec(cube.max(), Vec3::splat(1.0));
    for v in cube.vertices() {
        near(v.normal.length(), 1.0, 1e-5);
    }
    assert!(live_faces_out(&super::Mesh::sphere(1.0, 12)));
    assert!(live_faces_out(&super::Mesh::cylinder(1.0, 2.0, 10)));
    let plane = super::Mesh::plane(Vec2::new(4.0, 2.0));
    assert_eq!(plane.indices().len(), 6);
    let p = plane.vertices();
    assert!((p[1].position - p[0].position).cross(p[2].position - p[0].position).y > 0.0);
}

#[test]
fn mesh_without_normals_gets_flat_ones() {
    let mesh = super::Mesh::new(vec![vtx(0.0, 0.0, 0.0), vtx(1.0, 0.0, 0.0), vtx(0.0, 0.0, -1.0), vtx(1.0, 0.0, -1.0)], vec![0, 1, 2, 2, 1, 3]);
    assert_eq!(mesh.vertices().len(), 6);
    for v in mesh.vertices() {
        check_vec(v.normal, Vec3::new(0.0, 1.0, 0.0));
    }
    let loose = super::Mesh::new(vec![vtx(0.0, 0.0, 0.0), vtx(1.0, 0.0, 0.0), vtx(0.0, 1.0, 0.0)], vec![]);
    assert_eq!(loose.indices().len(), 3);
    check_vec(loose.vertices()[0].normal, Vec3::new(0.0, 0.0, 1.0));
    let bad = super::Mesh::new(vec![vtx(0.0, 0.0, 0.0), vtx(1.0, 0.0, 0.0), vtx(0.0, 1.0, 0.0)], vec![0, 1, 7]);
    assert!(bad.indices().is_empty());
}

#[test]
fn model_parses_a_bitmodel() {
    let model = Model::parse(CRATE, Path::new(""), "crate.bitmodel");
    assert!(model.is_some());
    let data = model.0.as_ref().unwrap();
    assert_eq!(data.meshes.len(), 2);
    assert_eq!(data.nodes.len(), 3);
    let tri = &data.meshes[data.nodes[1].mesh as usize];
    let quad = &data.meshes[data.nodes[2].mesh as usize];
    near(tri.look.tint.r, 0.5, 1e-6);
    near(tri.look.emission, 0.5, 1e-6);
    near(quad.geometry.vertices()[0].tint.g, 0.0, 1e-6);
    near(quad.look.tint.r, 1.0, 1e-6);
    assert_eq!(model.animations().len(), 2);
    assert_eq!(model.nodes()[1], "lid");
    let rest = model.pose("", 0.0);
    check_vec(position_of(&rest[1]), Vec3::new(2.0, 1.0, 0.0));
    check_vec(rest[2].transform_point(Vec3::new(1.0, 0.0, 0.0)), Vec3::new(2.0, 0.0, 0.0));
}

#[test]
fn model_rejects_other_formats() {
    assert!(!parse(r#"{"Format": "gltf"}"#).is_some());
    assert!(!parse("not json").is_some());
    assert!(parse(r#"{"Format": "bitmodel"}"#).is_some());
}

#[test]
fn model_animations_interpolate() {
    let model = parse(CRATE);
    check_vec(position_of(&model.pose("open", 0.5)[1]), Vec3::new(0.0, 1.0, -3.0));
    check_vec(position_of(&model.pose("open", 0.25)[1]), Vec3::new(2.5, 1.0, 0.0));
    check_vec(position_of(&model.pose("open", 5.0)[1]), Vec3::new(0.0, 1.0, -4.0));
    near(model.pose("spin", 2.5)[1].m[0], model.pose("spin", 0.5)[1].m[0], 1e-5);
    near(model.pose("spin", 0.5)[1].m[0], 2.0, 1e-5);
    near(model.animation("open").duration(), 1.0, 1e-6);
    near(model.animation("spin").duration(), 2.0, 1e-6);
    assert!(!model.animation("missing").is_some());
}

#[test]
fn model_events_fire_once_per_pass() {
    let model = parse(CRATE);
    let (open, spin) = (model.animation("open"), model.animation("spin"));
    assert!(open.fired("creak", 0.2, 0.3));
    assert!(!open.fired("creak", 0.3, 0.4));
    assert!(!open.fired("creak", 1.2, 1.3));
    assert!(spin.fired("tick", 2.4, 2.6));
    assert!(!spin.fired("tick", 2.6, 4.4));
    assert!(spin.fired("tick", 0.5, 0.6));
    assert!(!spin.fired("tick", 0.4, 0.5));
}

#[test]
fn model_sockets_follow_their_node() {
    let model = parse(CRATE);
    let handle = model.socket("handle", "", 0.0).expect("handle");
    check_vec(position_of(&handle), Vec3::new(2.0, 2.0, 0.0));
    let moved = model.socket("handle", "open", 1.0).expect("moved");
    check_vec(position_of(&moved), Vec3::new(0.0, 2.0, -4.0));
    assert!(model.socket("nope", "", 0.0).is_none());
}

#[test]
fn screen_draw_queues_every_mesh() {
    reset();
    let model = parse(CRATE);
    draw(&Model3D { source: model, position: Vec3::new(10.0, 0.0, 0.0), ..Default::default() });
    draw(&Model3D { source: Model::from_mesh(&super::Mesh::cube(Vec3::splat(1.0)), Material::default()), ..Default::default() });
    draw_light(PointLight3D::default());
    STATE.with(|s| {
        let s = s.borrow();
        assert_eq!(s.queue.len(), 3);
        check_vec(position_of(&s.queue[0].world), Vec3::new(12.0, 1.0, 0.0));
        assert_eq!(s.lights.len(), 1);
    });
    reset();
    STATE.with(|s| assert!(s.borrow().queue.is_empty()));
}

#[test]
fn camera3d_projects_onto_the_screen() {
    let camera = Camera3D { position: Vec3::new(0.0, 0.0, 5.0), target: Vec3::ZERO, ..Default::default() };
    let size = crate::screen::size();
    if size.x > 0.0 {
        check_vec(camera.ray(size * 0.5), Vec3::new(0.0, 0.0, -1.0));
    }
    assert!(camera.to_screen(Vec3::new(0.0, 0.0, 10.0)).is_none());
}

#[test]
fn cameras_draw_in_their_viewport() {
    let mut camera = Camera3D {
        position: Vec3::new(0.0, 0.0, 10.0),
        target: Vec3::ZERO,
        viewport: crate::math::Rect::new(100.0, 50.0, 200.0, 100.0),
        ..Default::default()
    };
    assert!(camera.area().x == 100.0 && camera.area().width == 200.0);
    let centre = camera.to_screen(Vec3::ZERO).expect("centre");
    near(centre.x, 200.0, 1e-3);
    near(centre.y, 100.0, 1e-3);
    check_vec(camera.ray(Vec2::new(200.0, 100.0)), Vec3::new(0.0, 0.0, -1.0));
    check_vec(camera.ray_origin(Vec2::new(200.0, 100.0)), Vec3::new(0.0, 0.0, 10.0));
    let right = camera.to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    assert!(right.x > 200.0 && right.x < 300.0);
    near(camera.ray(right).dot(Vec3::new(2.0, 0.0, -10.0).normalize()), 1.0, 1e-4);
    camera.orthographic = true;
    let side = camera.to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    near(camera.to_screen(Vec3::new(2.0, 0.0, -50.0)).unwrap().x, side.x, 1e-3);
    check_vec(camera.ray(side), Vec3::new(0.0, 0.0, -1.0));
    check_vec_e(camera.ray_origin(side), Vec3::new(2.0, 0.0, 10.0 - camera.near), 1e-3);
}

#[test]
fn lines_and_points_become_quads_facing_the_camera() {
    let camera = Camera3D {
        position: Vec3::new(0.0, 5.0, 10.0),
        target: Vec3::ZERO,
        viewport: crate::math::Rect::new(0.0, 0.0, 400.0, 300.0),
        ..Default::default()
    };
    assert!(overlay_mesh(&camera, &[], &[]).is_none());
    let lines = [
        Line3D { from: Vec3::new(-1.0, 0.0, 0.0), to: Vec3::new(1.0, 0.0, 0.0), width: 2.0, ..Default::default() },
        Line3D { from: Vec3::new(0.0, 0.0, 20.0), to: Vec3::new(0.0, 1.0, 20.0), ..Default::default() },
    ];
    let points = [Point3D { position: Vec3::new(0.0, 1.0, 0.0), on_top: true, ..Default::default() }];
    let mesh = overlay_mesh(&camera, &lines, &points).expect("mesh");
    assert_eq!(mesh.vertices.len(), 8);
    assert_eq!(mesh.indices.len(), 12);
    for t in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (mesh.vertices[t[0] as usize].position, mesh.vertices[t[1] as usize].position, mesh.vertices[t[2] as usize].position);
        assert!((b - a).cross(c - a).dot(camera.position - a) > 0.0);
    }
    let p = (mesh.vertices[4].position + mesh.vertices[6].position) * 0.5;
    assert!(p.distance(camera.position) < 1.0);
    let (shown, wanted) = (camera.to_screen(p).unwrap(), camera.to_screen(Vec3::new(0.0, 1.0, 0.0)).unwrap());
    near(shown.x, wanted.x, 0.01);
    near(shown.y, wanted.y, 0.01);
}

// ---------------------------------------------------------------- ModelFile and Modeling

/// Every triangle of a closed mesh around `centre` faces away from it.
fn faces_out(mesh: &FileMesh, centre: Vec3) -> bool {
    (0..m::face_count(mesh) as u32).all(|f| {
        let n = m::face_normal(mesh, f);
        n == Vec3::ZERO || n.dot(m::face_centre(mesh, f) - centre) >= -1e-5
    })
}

/// Every edge is shared by exactly two faces going opposite ways (matched by position).
fn closed(mesh: &FileMesh) -> bool {
    let key = |p: Vec3| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64, (p.z * 1e4).round() as i64);
    let mut edges: BTreeMap<((i64, i64, i64), (i64, i64, i64)), i32> = BTreeMap::new();
    for t in mesh.indices.chunks_exact(3) {
        for k in 0..3 {
            let (a, b) = (key(mesh.vertices[t[k] as usize].position), key(mesh.vertices[t[(k + 1) % 3] as usize].position));
            if a != b {
                *edges.entry((a, b)).or_default() += 1;
            }
        }
    }
    edges.iter().all(|(&(a, b), &count)| count == 1 && edges.get(&(b, a)) == Some(&1))
}

const EXAMPLE: &str = r#"{
  "Format": "bitmodel",
  "Version": 1,
  "Materials": {
    "wood":  {"Color": [0.55, 0.35, 0.2, 1]},
    "glow":  {"Color": [1, 0.9, 0.4, 1], "Emission": 1, "Unlit": true},
    "skin":  {"Texture": "hero.png", "Filter": "linear"}
  },
  "Meshes": {
    "crate": {
      "Material": "wood",
      "Positions": [-0.5, -0.5, 0.5,  0.5, -0.5, 0.5,  0.5, 0.5, 0.5,  -0.5, 0.5, 0.5],
      "Normals":   [0, 0, 1,  0, 0, 1,  0, 0, 1,  0, 0, 1],
      "Uvs":       [0, 1,  1, 1,  1, 0,  0, 0],
      "Colors":    [1, 0, 0, 1,  1, 1, 1, 1,  1, 1, 1, 1,  1, 1, 1, 1],
      "Indices":   [0, 1, 2,  0, 2, 3]
    }
  },
  "Nodes": [
    {"Name": "root", "Parent": -1},
    {"Name": "lid", "Parent": 0, "Mesh": "crate", "Position": [0, 0.5, 0], "Rotation": [0, 0, 0, 1], "Scale": [1, 0.2, 1]}
  ],
  "Animations": {
    "open": {
      "Duration": 0.5,
      "Loop": false,
      "Tracks": [
        {"Node": "lid", "Property": "Rotation", "Interpolation": "Linear",
         "Times": [0, 0.5], "Values": [0, 0, 0, 1,  -0.5, 0, 0, 0.866]},
        {"Node": "root", "Property": "Position", "Interpolation": "Step", "Times": [0, 0.25], "Values": [0, 0, 0, 0, 1, 0]}
      ],
      "Events": {"creak": [0.1]}
    }
  },
  "Sockets": {
    "handle": {"Node": "lid", "Position": [0, 0.1, -0.5], "Rotation": [0, 0, 0, 1]}
  }
}"#;

fn example() -> ModelFile {
    ModelFile::parse(EXAMPLE, "example").expect("example")
}

#[test]
fn model_file_reads_everything() {
    let file = example();
    assert_eq!(file.materials.len(), 3);
    near(file.materials["wood"].tint.g, 0.35, 1e-6);
    assert!(file.materials["glow"].unlit);
    assert_eq!(file.materials["skin"].texture, "hero.png");
    assert_eq!(file.materials["skin"].texture_filter, Filter::Linear);
    let crate_mesh = &file.meshes["crate"];
    assert_eq!(crate_mesh.vertices.len(), 4);
    assert_eq!(crate_mesh.indices.len(), 6);
    near(crate_mesh.vertices[0].tint.g, 0.0, 1e-6);
    near(crate_mesh.vertices[0].uv.y, 1.0, 1e-6);
    assert_eq!(file.nodes.len(), 2);
    assert_eq!(file.nodes[1].parent, 0);
    assert_eq!(file.find_node("lid"), 1);
    assert_eq!(file.find_node("nobody"), -1);
    let open = &file.animations["open"];
    assert!(!open.looping);
    near(open.length(), 0.5, 1e-6);
    assert_eq!(open.tracks.len(), 2);
    assert!(open.tracks[1].step);
    assert_eq!(open.events["creak"].len(), 1);
    assert_eq!(file.sockets["handle"].node, "lid");
}

#[test]
fn model_file_refuses_what_is_not_a_bitmodel() {
    assert!(ModelFile::parse("not json", "x").is_none());
    assert!(ModelFile::parse(r#"{"Format": "bitmusic"}"#, "x").is_none());
    assert!(ModelFile::parse(r#"{"Format": "bitmodel"}"#, "x").is_some());
}

#[test]
fn model_file_saves_the_same_bytes_it_reads() {
    let file = example();
    let once = file.to_json();
    let again = ModelFile::parse(&once, "again").expect("again");
    assert_eq!(again, file);
    assert_eq!(again.to_json(), once);
    let at = |s: &str| once.find(s).unwrap_or(usize::MAX);
    assert!(at("\"Format\": \"bitmodel\"") < at("\"Materials\""));
    assert!(at("\"Materials\"") < at("\"Meshes\""));
    assert!(at("\"Meshes\"") < at("\"Nodes\""));
    assert!(at("\"Nodes\"") < at("\"Animations\""));
    assert!(at("\"Animations\"") < at("\"Sockets\""));
    assert!(once.contains("0.55"));
    assert!(!once.contains("\"Rotation\": [0, 0, 0, 1]"));
    assert!(!once.contains("\"Interpolation\": \"Linear\""));
}

#[test]
fn model_file_writes_numbers_with_six_decimals() {
    let mut file = ModelFile::default();
    file.nodes.push(Node { name: "n".into(), position: Vec3::new(0.1, -0.0, 1.0 / 3.0), ..Default::default() });
    assert!(file.to_json().contains("[0.1, 0, 0.333333]"));
}

#[test]
fn model_file_becomes_the_same_model_as_parse() {
    let file = example();
    let a = parse(EXAMPLE);
    let b = Model::from_file(&file, Path::new(""), "example");
    assert!(a.is_some() && b.is_some());
    assert_eq!(a.nodes(), b.nodes());
    for t in [0.0, 0.1, 0.3, 0.5] {
        let (pa, pb, pc) = (a.pose("open", t), b.pose("open", t), m::pose(&file, "open", t));
        assert_eq!(pa.len(), pc.len());
        for i in 0..pa.len() {
            for k in 0..16 {
                near(pa[i].m[k], pb[i].m[k], 1e-6);
                near(pa[i].m[k], pc[i].m[k], 1e-6);
            }
        }
    }
    assert!(a.socket("handle", "", 0.0).is_some() && b.socket("handle", "", 0.0).is_some());
}

#[test]
fn model_file_writes_physical_materials_as_version2() {
    let mut file = example();
    assert!(file.to_json().contains("\"Version\": 1"));
    let skin = file.materials.get_mut("skin").unwrap();
    skin.metallic = 0.25;
    skin.roughness = 0.5;
    skin.normal = "hero_n.png".into();
    skin.normal_scale = 0.8;
    skin.metal_rough = "hero_mr.png".into();
    skin.occlusion = "hero_ao.png".into();
    skin.occlusion_strength = 0.5;
    skin.emission_texture = "hero_e.png".into();
    skin.alpha_cutoff = 0.5;
    skin.double_sided = true;
    assert!(skin.physical());
    let skin = skin.clone();
    let json = file.to_json();
    assert!(json.contains("\"Version\": 2"));
    assert!(json.contains("\"Roughness\": 0.5, \"Normal\": \"hero_n.png\", \"NormalScale\": 0.8"));
    let back = ModelFile::parse(&json, "back").expect("back");
    assert_eq!(back.materials["skin"], skin);
    assert_eq!(back.to_json(), json);
    let clamped = ModelFile::parse(r#"{"Format": "bitmodel", "Version": 2, "Materials": {"m": {"Metallic": 3, "Roughness": -1}}}"#, "c").unwrap();
    assert_eq!(clamped.materials["m"].metallic, 1.0);
    assert_eq!(clamped.materials["m"].roughness, 0.0);
}

#[test]
fn model_file_saves_to_disk() {
    let file = example();
    let path = std::env::temp_dir().join("BitMotorRustTests").join("model.bitmodel");
    assert!(file.save(&path));
    assert_eq!(ModelFile::load(&path).expect("load"), file);
}

#[test]
fn modeling_primitives_are_closed_and_face_out() {
    for mesh in [m::cube(Vec3::splat(1.0)), m::sphere(0.5, 12), m::cylinder(0.5, 1.0, 8), m::cone(0.5, 1.0, 8)] {
        assert!(faces_out(&mesh, Vec3::ZERO));
        let mut welded = mesh.clone();
        m::clear_normals(&mut welded);
        assert!(closed(&welded));
        let mut one = ModelFile::default();
        one.meshes.insert("m".into(), mesh);
        assert!(m::check(&one).is_empty());
    }
    let plane = m::plane(Vec2::new(2.0, 2.0), 3);
    assert_eq!(m::face_count(&plane), 18);
    assert_eq!(m::faces_facing(&plane, Vec3::new(0.0, 1.0, 0.0), 1.0).len(), 18);
    check_vec(m::bounds_of(&plane).max, Vec3::new(1.0, 0.0, 1.0));
}

#[test]
fn modeling_welds_and_normals() {
    let mut cube = m::cube(Vec3::splat(1.0));
    assert_eq!(cube.vertices.len(), 24);
    m::weld(&mut cube, 1e-5);
    assert_eq!(cube.vertices.len(), 24);
    for v in &mut cube.vertices {
        v.uv = Vec2::ZERO;
    }
    m::clear_normals(&mut cube);
    assert_eq!(cube.vertices.len(), 8);
    assert_eq!(m::face_count(&cube), 12);
    m::smooth_normals(&mut cube);
    assert_eq!(cube.vertices.len(), 8);
    near(cube.vertices[0].normal.length(), 1.0, 1e-5);
    m::flat_normals(&mut cube);
    assert_eq!(cube.vertices.len(), 24);
    assert!(faces_out(&cube, Vec3::ZERO));
}

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

#[test]
fn modeling_extrudes_the_top_of_a_cube() {
    let mut cube = m::cube(Vec3::splat(1.0));
    let top = m::faces_facing(&cube, UP, 1.0);
    assert_eq!(top.len(), 2);
    let moved = m::extrude(&mut cube, &top, 0.5);
    assert_eq!(moved, top);
    assert_eq!(m::face_count(&cube), 20);
    check_vec(m::bounds_of(&cube).max, Vec3::new(0.5, 1.0, 0.5));
    assert!(faces_out(&cube, Vec3::new(0.0, 0.25, 0.0)));
    let mut welded = cube.clone();
    m::clear_normals(&mut welded);
    assert!(closed(&welded));
    let mut hole = m::cube(Vec3::splat(1.0));
    let lid = m::faces_facing(&hole, UP, 1.0);
    let inner = m::inset(&mut hole, &lid, 0.3);
    m::extrude(&mut hole, &inner, -0.2);
    check_vec(m::bounds_of(&hole).max, Vec3::splat(0.5));
    near(m::bounds_of(&hole).min.y, -0.5, 1e-5);
}

#[test]
fn modeling_insets_and_subdivides() {
    let mut plane = m::plane(Vec2::new(1.0, 1.0), 1);
    let inner = m::inset(&mut plane, &[0], 0.5);
    assert_eq!(inner.len(), 1);
    assert_eq!(m::face_count(&plane), 8);
    assert_eq!(m::faces_facing(&plane, UP, 1.0).len(), 8);
    let mut tri = m::plane(Vec2::new(1.0, 1.0), 1);
    let four = m::subdivide(&mut tri, &[0, 1]);
    assert_eq!(four.len(), 8);
    assert_eq!(m::face_count(&tri), 8);
    assert_eq!(tri.vertices.len(), 9);
    assert_eq!(m::faces_facing(&tri, UP, 1.0).len(), 8);
}

#[test]
fn modeling_paints_only_the_chosen_faces() {
    let mut cube = m::cube(Vec3::splat(1.0));
    m::clear_normals(&mut cube);
    let top = m::faces_facing(&cube, UP, 1.0);
    m::paint(&mut cube, &top, colors::RED);
    for f in 0..12u32 {
        let chosen = top.contains(&f);
        for k in 0..3 {
            let tint = cube.vertices[cube.indices[(f * 3 + k) as usize] as usize].tint;
            assert_eq!(tint, if chosen { colors::RED } else { colors::WHITE });
        }
    }
    m::palette_uv(&mut cube, &top, 5, 4, 2);
    let uv = cube.vertices[cube.indices[(top[0] * 3) as usize] as usize].uv;
    near(uv.x, 1.5 / 4.0, 1e-4);
    near(uv.y, 1.5 / 2.0, 1e-4);
    let all = m::all_faces(&cube);
    m::box_uv(&mut cube, &all, 1.0);
    assert_eq!(m::face_count(&cube), 12);
}

#[test]
fn modeling_flips_deletes_mirrors_and_appends() {
    let mut cube = m::cube(Vec3::splat(1.0));
    let all = m::all_faces(&cube);
    m::flip(&mut cube, &all);
    assert!(!faces_out(&cube, Vec3::ZERO));
    m::flip(&mut cube, &all);
    assert!(faces_out(&cube, Vec3::ZERO));
    let top = m::faces_facing(&cube, UP, 1.0);
    m::delete(&mut cube, &top);
    assert_eq!(m::face_count(&cube), 10);
    assert_eq!(cube.vertices.len(), 20);

    let mut half = m::cube(Vec3::splat(1.0));
    m::transform_all(&mut half, &Mat4::translate(Vec3::new(0.5, 0.0, 0.0)));
    let left = m::faces_facing(&half, Vec3::new(-1.0, 0.0, 0.0), 1.0);
    m::delete(&mut half, &left);
    m::mirror(&mut half, 0);
    assert_eq!(m::face_count(&half), 20);
    check_vec(m::bounds_of(&half).min, Vec3::new(-1.0, -0.5, -0.5));
    assert!(faces_out(&half, Vec3::ZERO));
    let mut both = m::cube(Vec3::splat(1.0));
    let added = m::append(&mut both, &m::cube(Vec3::splat(1.0)), &Mat4::translate(Vec3::new(3.0, 0.0, 0.0)));
    assert_eq!(added.len(), 12);
    assert_eq!(added[0], 12);
    assert_eq!(m::connected(&both, &[0]).len(), 12);
    let mut flipped = m::cube(Vec3::splat(1.0));
    m::transform_all(&mut flipped, &Mat4::scale(Vec3::new(-1.0, 1.0, 1.0)));
    assert!(faces_out(&flipped, Vec3::ZERO));
}

#[test]
fn modeling_moves_corners_together() {
    let mut cube = m::cube(Vec3::splat(1.0));
    let corner = m::same_place(&cube, &[0]);
    assert_eq!(corner.len(), 3);
    m::transform(&mut cube, &corner, &Mat4::translate(Vec3::new(0.0, -1.0, 0.0)));
    near(m::bounds_of(&cube).min.y, -1.5, 1e-5);
}

#[test]
fn modeling_raycasts_faces() {
    let cube = m::cube(Vec3::splat(1.0));
    let hit = m::raycast(&cube, &Mat4::translate(UP), Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, -1.0, 0.0)).expect("hit");
    near(hit.distance, 3.5, 1e-5);
    check_vec(hit.point, Vec3::new(0.0, 1.5, 0.0));
    assert!(m::face_normal(&cube, hit.face).y > 0.99);
    assert!(m::raycast(&cube, &Mat4::IDENTITY, Vec3::splat(5.0), UP).is_none());
}

#[test]
fn modeling_is_deterministic() {
    let build = || {
        let mut file = ModelFile::default();
        let mut tower = m::cylinder(0.5, 2.0, 8);
        let facing = m::faces_facing(&tower, UP, 1.0);
        let top = m::inset(&mut tower, &facing, 0.3);
        m::extrude(&mut tower, &top, -0.2);
        m::subdivide(&mut tower, &top);
        m::paint(&mut tower, &top, colors::SLATE);
        file.meshes.insert("tower".into(), tower);
        file.nodes.push(Node { name: "tower".into(), mesh: "tower".into(), ..Default::default() });
        file.to_json()
    };
    assert_eq!(build(), build());
}

#[test]
fn modeling_renames_and_keeps_references() {
    let mut file = example();
    assert!(m::rename(&mut file, Part::Node, "lid", "top"));
    assert_eq!(file.nodes[1].name, "top");
    assert_eq!(file.animations["open"].tracks[0].node, "top");
    assert_eq!(file.sockets["handle"].node, "top");
    assert!(m::rename(&mut file, Part::Mesh, "crate", "box"));
    assert_eq!(file.nodes[1].mesh, "box");
    assert!(m::rename(&mut file, Part::Material, "wood", "oak"));
    assert_eq!(file.meshes["box"].material, "oak");
    assert!(!m::rename(&mut file, Part::Material, "oak", "glow"));
    assert!(!m::rename(&mut file, Part::Socket, "nothing", "x"));
    assert_eq!(m::unique_name(&file, Part::Node, "top"), "top2");
    assert_eq!(m::unique_name(&file, Part::Node, "arm"), "arm");
    assert!(m::check(&file).is_empty());
}

#[test]
fn modeling_removes_nodes_keeping_their_children_in_place() {
    let mut file = ModelFile::default();
    file.nodes = vec![
        Node { name: "a".into(), position: Vec3::new(1.0, 0.0, 0.0), rotation: Quat::from_axis_angle(UP, PI / 2.0), ..Default::default() },
        Node { name: "b".into(), parent: 0, position: Vec3::new(0.0, 0.0, -2.0), ..Default::default() },
        Node { name: "c".into(), parent: 1, position: UP, ..Default::default() },
    ];
    file.sockets.insert("tip".into(), Socket { node: "b".into(), ..Default::default() });
    let before = position_of(&m::pose(&file, "", 0.0)[2]);
    m::remove_node(&mut file, 1);
    assert_eq!(file.nodes.len(), 2);
    assert_eq!(file.nodes[1].name, "c");
    assert_eq!(file.nodes[1].parent, 0);
    check_vec(position_of(&m::pose(&file, "", 0.0)[1]), before);
    assert!(file.sockets.is_empty());
}

#[test]
fn modeling_reparents_keeping_parents_first() {
    let mut file = ModelFile::default();
    for n in ["root", "arm", "hand"] {
        file.nodes.push(Node { name: n.into(), ..Default::default() });
    }
    file.nodes[2].parent = 0;
    assert!(m::set_parent(&mut file, 1, 2));
    assert!(file.find_node("hand") < file.find_node("arm"));
    assert_eq!(file.nodes[file.find_node("arm") as usize].parent, file.find_node("hand"));
    assert_eq!(file.nodes[file.find_node("hand") as usize].parent, file.find_node("root"));
    let (root, arm) = (file.find_node("root"), file.find_node("arm"));
    assert!(!m::set_parent(&mut file, root, arm));
    assert!(!m::set_parent(&mut file, 0, 0));
    assert!(m::check(&file).is_empty());
}

#[test]
fn modeling_sets_and_removes_keys() {
    let mut file = ModelFile::default();
    file.nodes.push(Node { name: "box".into(), position: UP, ..Default::default() });
    assert!(m::set_key(&mut file, "jump", "box", Property::Position, 1.0, &[0.0, 3.0, 0.0]));
    assert!(m::set_key(&mut file, "jump", "box", Property::Position, 0.0, &[0.0, 1.0, 0.0]));
    assert!(m::set_key(&mut file, "jump", "box", Property::Position, 1.0, &[0.0, 2.0, 0.0]));
    assert!(!m::set_key(&mut file, "jump", "box", Property::Rotation, 0.0, &[0.0, 0.0, 0.0]));
    let track = &file.animations["jump"].tracks[0];
    assert_eq!(track.times, vec![0.0, 1.0]);
    assert_eq!(track.values, vec![0.0, 1.0, 0.0, 0.0, 2.0, 0.0]);
    near(m::value_at(&file, "jump", "box", Property::Position, 0.5)[1], 1.5, 1e-5);
    near(position_of(&m::pose(&file, "jump", 0.5)[0]).y, 1.5, 1e-5);
    near(m::value_at(&file, "jump", "box", Property::Scale, 0.5)[0], 1.0, 1e-5);
    assert!(m::remove_key(&mut file, "jump", "box", Property::Position, 0.0));
    assert!(m::remove_key(&mut file, "jump", "box", Property::Position, 1.0));
    assert!(file.animations["jump"].tracks.is_empty());
    assert!(!m::remove_key(&mut file, "jump", "box", Property::Position, 1.0));
}

#[test]
fn modeling_checks_models() {
    let mut file = example();
    assert!(m::check(&file).is_empty());
    file.nodes[1].mesh = "nothing".into();
    let crate_mesh = file.meshes.get_mut("crate").unwrap();
    crate_mesh.material = "gone".into();
    crate_mesh.indices.push(99);
    file.animations.get_mut("open").unwrap().tracks[0].values.pop();
    file.sockets.get_mut("handle").unwrap().node = "ghost".into();
    let found: Vec<Issue> = m::check(&file).iter().map(|p| p.issue).collect();
    for issue in [Issue::MissingMesh, Issue::MissingMaterial, Issue::BadIndex, Issue::BadTrack, Issue::MissingNode, Issue::UnusedMesh] {
        assert!(found.contains(&issue), "{issue:?} not found");
    }
}

#[test]
fn modeling_imports_obj() {
    let obj = "# a quad and a triangle
mtllib scene.mtl
v -1 0 1
v 1 0 1
v 1 0 -1
v -1 0 -1 1 0 0
vt 0 0
vt 1 0
vt 1 1
vt 0 1
vn 0 1 0
o floor
usemtl stone
f 1/1/1 2/2/1 3/3/1 4/4/1
o roof
usemtl stone
f -4//1 -3//1 -2//1
";
    let mtl = "newmtl stone
Kd 0.5 0.5 0.6
d 0.75
Ke 0.2 0.1 0
map_Kd textures\\stone.png
";
    let file = m::import_obj(obj, mtl, "scene.obj").expect("obj");
    assert_eq!(file.meshes.len(), 2);
    assert_eq!(file.nodes.len(), 2);
    let floor = &file.meshes["floor"];
    assert_eq!(m::face_count(floor), 2);
    assert_eq!(floor.material, "stone");
    near(floor.vertices[0].uv.y, 1.0, 1e-6);
    assert_eq!(floor.vertices[3].tint, colors::Color::new(1.0, 0.0, 0.0, 1.0));
    assert_eq!(m::faces_facing(floor, UP, 1.0).len(), 2);
    let stone = &file.materials["stone"];
    near(stone.tint.b, 0.6, 1e-6);
    near(stone.tint.a, 0.75, 1e-6);
    near(stone.emission, 0.2, 1e-6);
    assert_eq!(stone.texture, "textures/stone.png");
    assert!(m::import_obj("v 0 0 0\n", "", "obj").is_none());
}

#[test]
fn modeling_exports_obj_that_reads_back() {
    let file = example();
    let out = m::export_obj(&file, "crate.mtl", "", 0.0);
    assert!(out.obj.contains("mtllib crate.mtl"));
    assert!(out.obj.contains("o lid"));
    assert!(out.mtl.contains("newmtl wood"));
    let back = m::import_obj(&out.obj, &out.mtl, "obj").expect("back");
    let lid = &back.meshes["lid"];
    assert_eq!(m::face_count(lid), 2);
    near(m::bounds_of(lid).max.y, 0.6, 1e-5);
    near(back.materials["wood"].tint.r, 0.55, 1e-6);
    near(back.materials["glow"].emission, 1.0, 1e-6);
    assert!(back.materials["glow"].unlit);
    assert_eq!(m::export_obj(&file, "model.mtl", "", 0.0).obj, m::export_obj(&file, "model.mtl", "", 0.0).obj);
}

fn no_files(_: &str) -> Option<Vec<u8>> {
    None
}

#[test]
fn modeling_glb_goes_there_and_back() {
    let mut file = example();
    file.materials.get_mut("glow").unwrap().emission = 2.0;
    let glb = m::export_glb(&file);
    assert!(glb.len() > 20);
    assert_eq!(glb, m::export_glb(&file));
    let back = m::import_gltf(&glb, &no_files, "crate").expect("glb");
    assert!(back.notes.is_empty(), "{:?}", back.notes);
    let b = &back.file;
    assert_eq!(b.nodes.len(), file.nodes.len());
    assert_eq!(b.nodes[1].name, "lid");
    assert_eq!(b.nodes[1].parent, 0);
    check_vec(b.nodes[1].scale, Vec3::new(1.0, 0.2, 1.0));
    let crate_mesh = &b.meshes["crate"];
    assert_eq!(m::face_count(crate_mesh), 2);
    assert_eq!(crate_mesh.material, "wood");
    near(crate_mesh.vertices[0].tint.r, 1.0, 1e-4);
    near(b.materials["wood"].tint.g, 0.35, 1e-4);
    near(b.materials["glow"].emission, 2.0, 1e-5);
    assert!(b.materials["glow"].unlit);
    assert_eq!(b.materials["skin"].texture, "hero.png");
    assert_eq!(b.materials["skin"].texture_filter, Filter::Linear);
    let open = &b.animations["open"];
    assert!(!open.looping);
    near(open.length(), 0.5, 1e-6);
    assert_eq!(open.tracks.len(), 2);
    assert!(open.tracks[1].step);
    assert_eq!(open.events["creak"].len(), 1);
    assert_eq!(b.sockets["handle"].node, "lid");
    for t in [0.0, 0.2, 0.5] {
        let (pa, pb) = (m::pose(&file, "open", t), m::pose(b, "open", t));
        for i in 0..pa.len() {
            for k in 0..16 {
                near(pa[i].m[k], pb[i].m[k], 1e-4);
            }
        }
    }
}

#[test]
fn modeling_gltf_keeps_physical_materials() {
    let mut file = example();
    let skin = file.materials.get_mut("skin").unwrap();
    skin.metallic = 1.0;
    skin.roughness = 0.3;
    skin.normal = "hero_n.png".into();
    skin.normal_scale = 0.5;
    skin.metal_rough = "hero_mr.png".into();
    skin.occlusion = "hero_ao.png".into();
    skin.occlusion_strength = 0.75;
    skin.emission_texture = "hero_e.png".into();
    skin.emission = 1.0;
    skin.alpha_cutoff = 0.4;
    skin.double_sided = true;
    let back = m::import_gltf(&m::export_glb(&file), &no_files, "crate").expect("glb");
    assert!(back.notes.is_empty(), "{:?}", back.notes);
    let b = &back.file.materials["skin"];
    near(b.metallic, 1.0, 1e-6);
    near(b.roughness, 0.3, 1e-6);
    assert_eq!(b.texture, "hero.png");
    assert_eq!(b.normal, "hero_n.png");
    near(b.normal_scale, 0.5, 1e-6);
    assert_eq!(b.metal_rough, "hero_mr.png");
    assert_eq!(b.occlusion, "hero_ao.png");
    near(b.occlusion_strength, 0.75, 1e-6);
    assert_eq!(b.emission_texture, "hero_e.png");
    near(b.alpha_cutoff, 0.4, 1e-6);
    assert!(b.double_sided);
    assert!(!back.file.materials["wood"].physical());
}

fn base64_of(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(ABC[(n >> 18 & 63) as usize] as char);
        out.push(ABC[(n >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 { ABC[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { ABC[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[test]
fn modeling_reads_gltf_text() {
    let mut bin: Vec<u8> = Vec::new();
    for f in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    bin.extend_from_slice(&[0, 1, 2, 0]);
    for f in [0f32, 1.] {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    for _ in 0..6 {
        for f in [0f32, 0., 0., 1.] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let gltf = format!(
        r#"{{
      "asset": {{"version": "2.0"}},
      "buffers": [{{"byteLength": {}, "uri": "data:application/octet-stream;base64,{}"}}],
      "bufferViews": [{{"buffer": 0, "byteOffset": 0, "byteLength": 36}}, {{"buffer": 0, "byteOffset": 36, "byteLength": 3}},
                      {{"buffer": 0, "byteOffset": 40, "byteLength": 8}}, {{"buffer": 0, "byteOffset": 48, "byteLength": 96}}],
      "accessors": [{{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}},
                    {{"bufferView": 1, "componentType": 5121, "count": 3, "type": "SCALAR"}},
                    {{"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR"}},
                    {{"bufferView": 3, "componentType": 5126, "count": 6, "type": "VEC4"}}],
      "materials": [{{"name": "red", "pbrMetallicRoughness": {{"baseColorFactor": [1, 0, 0, 1]}}}}],
      "meshes": [{{"name": "tri", "primitives": [{{"attributes": {{"POSITION": 0}}, "indices": 1, "material": 0}},
                                              {{"attributes": {{"POSITION": 0}}, "mode": 1}}]}}],
      "nodes": [{{"name": "holder", "children": [1]}},
                {{"name": "shape", "mesh": 0, "matrix": [2,0,0,0, 0,2,0,0, 0,0,2,0, 1,2,3,1], "skin": 0}}],
      "scenes": [{{"nodes": [0]}}],
      "animations": [{{"name": "spin", "samplers": [{{"input": 2, "output": 3, "interpolation": "CUBICSPLINE"}}],
                      "channels": [{{"sampler": 0, "target": {{"node": 1, "path": "rotation"}}}}]}}]
    }}"#,
        bin.len(),
        base64_of(&bin)
    );
    let result = m::import_gltf(gltf.as_bytes(), &no_files, "test").expect("gltf");
    let f = &result.file;
    assert_eq!(f.nodes.len(), 2);
    assert_eq!(f.nodes[1].name, "shape");
    assert_eq!(f.nodes[1].parent, 0);
    check_vec(f.nodes[1].position, Vec3::new(1.0, 2.0, 3.0));
    check_vec(f.nodes[1].scale, Vec3::splat(2.0));
    assert_eq!(f.meshes.len(), 1);
    assert_eq!(f.meshes["tri.0"].material, "red");
    assert_eq!(m::face_count(&f.meshes["tri.0"]), 1);
    assert_eq!(f.animations["spin"].tracks[0].values.len(), 8);
    assert!(result.notes.len() >= 3);
    assert!(m::check(f).is_empty());
    assert!(m::import_gltf(b"{}", &no_files, "x").is_none());
}

#[test]
fn modeling_survives_broken_gltf() {
    // Values of the wrong type and indices out of range: read as missing, never a panic.
    let broken = br#"{"asset": {"version": "2.0"}, "accessors": [{"bufferView": 9, "count": 1e12, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": "zero"}, "indices": 5}]}, {"primitives": "no"}],
        "nodes": [{"mesh": 0, "children": [0, 0, 99], "matrix": [1, 2]}, {"name": 5, "rotation": "x"}],
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1e309, 0, 0, 1], "baseColorTexture": {"index": 77}}}],
        "animations": [{"samplers": [{"input": 0, "output": 0}], "channels": [{"sampler": 0, "target": {"node": 0, "path": "rotation"}}]}],
        "extras": {"BitMotor": {"Animations": {"a": {"Events": {"e": [1, "x"]}}}, "Sockets": {"s": 3}}}}"#;
    let _ = m::import_gltf(broken, &no_files, "broken");
    let _ = m::import_gltf(b"glTF\x02\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff", &no_files, "short");
    let _ = BTreeSet::<i32>::new();
}
