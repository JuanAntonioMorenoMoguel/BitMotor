//! 15_Modeling: making a model in code with ModelFile and modeling::, the way BitModel (the editor) does, and
//! looking at it in a 3D view inside a panel (Camera3D::viewport) with Line3D and Point3D on top.
//! - A tower is built from a cylinder: the top is inset and pushed in (a hollow), painted, a cone roof floats
//!   above it and a flag waves on a pole (a node with a key-framed "wave" animation).
//! - The panel on the left edits it: extrude the selected faces, subdivide them, paint them, flat or smooth
//!   normals, wireframe, orthographic view, and save it as tower.bitmodel (in the save folder) or as OBJ and
//!   glTF. The panel on the right shows the nodes in a TreeView (drag one onto another to hang it there) and
//!   a ColorPicker for the chosen node's material, or for the paint.
//! - In the view: left click picks a face (and the ones that face the same way with Shift), right drag
//!   orbits, the wheel zooms. Selected faces show their corners as dots.
//! Esc quits.
use std::path::Path;

use bitmotor::input::{self, Key, MouseButton};
use bitmotor::math::PI;
use bitmotor::prelude::*;
use bitmotor::render::model::file::{Mesh as FileMesh, Node};
use bitmotor::render::model::modeling::{self, Faces};
use bitmotor::render::model::{self, lighting3d, Camera3D, Line3D, Model, Model3D, ModelFile, Point3D, Property};
use bitmotor::ui::jfx::{self as fx, TreeItem};

struct ModelingExample {
    file: ModelFile,
    model: Model,
    selected: Faces,
    yaw: f32,
    pitch: f32,
    distance: f32,
    time: f32,
    wireframe: bool,
    orthographic: bool,
    status: String,
    node: Option<usize>,
    tree_scroll: usize,
    tree_open: Vec<bool>,
    paint: Color,
}

fn make_tower() -> ModelFile {
    let mut f = ModelFile::default();
    f.materials.entry("stone".into()).or_default().tint = Color::hex(0xC8BCA8);
    f.materials.entry("roof".into()).or_default().tint = Color::hex(0xB04A3A);
    let cloth = f.materials.entry("cloth".into()).or_default();
    cloth.tint = Color::hex(0x3A7BD5);
    cloth.emission = 0.2;
    let mut tower = modeling::cylinder(0.8, 2.4, 10);
    tower.material = "stone".into();
    let up = modeling::faces_facing(&tower, vec3(0.0, 1.0, 0.0), 1.0);
    let top = modeling::inset(&mut tower, &up, 0.25);
    modeling::extrude(&mut tower, &top, -0.3);
    modeling::paint(&mut tower, &top, Color::hex(0x6E655A));
    let mut roof = modeling::cone(1.0, 1.0, 10);
    roof.material = "roof".into();
    let pole = modeling::cylinder(0.03, 0.8, 6);
    let mut flag = modeling::cube(vec3(0.5, 0.3, 0.02));
    flag.material = "cloth".into();
    modeling::transform_all(&mut flag, &Mat4::translate(vec3(0.25, 0.25, 0.0)));
    for (name, mesh) in [("tower", tower), ("roof", roof), ("pole", pole), ("flag", flag)] {
        f.meshes.insert(name.into(), mesh);
    }
    for (name, parent, position) in [("tower", -1, vec3(0.0, 1.2, 0.0)), ("roof", 0, vec3(0.0, 1.9, 0.0)), ("pole", 1, vec3(0.0, 0.85, 0.0)), ("flag", 2, vec3(0.0, 0.1, 0.0))] {
        f.nodes.push(Node { name: name.into(), mesh: name.into(), parent, position, ..Default::default() });
    }
    for k in 0..=4 {
        let q = Quat::from_axis_angle(vec3(0.0, 1.0, 0.0), (k as f32 * PI / 2.0).sin() * 0.6);
        modeling::set_key(&mut f, "wave", "flag", Property::Rotation, k as f32 * 0.4, &[q.x, q.y, q.z, q.w]);
    }
    f
}

impl ModelingExample {
    fn rebuild(&mut self) {
        self.model = Model::from_file(&self.file, Path::new(""), "model");
    }
    fn tower(&mut self) -> &mut FileMesh {
        self.file.meshes.entry("tower".into()).or_default()
    }
    fn view() -> Rect {
        Rect::new(200.0, 0.0, screen::width() - 420.0, screen::height())
    }
    fn camera(&self) -> Camera3D {
        let target = vec3(0.0, 1.5, 0.0);
        let offset = vec3(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos());
        Camera3D {
            position: target + offset * self.distance,
            target,
            orthographic: self.orthographic,
            height: self.distance * 0.8,
            viewport: Self::view(),
            ..Default::default()
        }
    }
    fn edited(&mut self, what: &str) {
        self.rebuild();
        self.status = what.into();
    }

    fn draw_panel(&mut self) {
        let inside = fx::panel(Rect::new(8.0, 8.0, 184.0, screen::height() - 16.0), "Tower");
        let mut y = inside.y;
        let mut row = |h: f32| {
            let r = Rect::new(inside.x, y, inside.width, h);
            y += h + 6.0;
            r
        };
        let faces = modeling::face_count(self.tower());
        fx::label(row(18.0), &format!("{faces} faces, {} selected", self.selected.len()), Align::Left);
        let any = !self.selected.is_empty();
        if fx::button(row(26.0), "Extrude 0.2", any) {
            let s = self.selected.clone();
            modeling::extrude(self.tower(), &s, 0.2);
            self.edited("Extruded");
        }
        if fx::button(row(26.0), "Subdivide", any) {
            let s = self.selected.clone();
            self.selected = modeling::subdivide(self.tower(), &s);
            self.edited("Subdivided");
        }
        if fx::button(row(26.0), "Paint", any) {
            let (s, paint) = (self.selected.clone(), self.paint);
            modeling::paint(self.tower(), &s, paint);
            self.edited("Painted");
        }
        if fx::button(row(26.0), "Flat normals", true) {
            modeling::flat_normals(self.tower());
            self.selected.clear();
            self.edited("Flat");
        }
        if fx::button(row(26.0), "Smooth normals", true) {
            modeling::smooth_normals(self.tower());
            self.selected.clear();
            self.edited("Smooth");
        }
        fx::check_box(row(26.0), "Wireframe", &mut self.wireframe, true);
        fx::check_box(row(26.0), "Orthographic", &mut self.orthographic, true);
        if fx::button(row(26.0), "Save .bitmodel", true) {
            let ok = self.file.save("tower.bitmodel");
            self.edited(if ok { "Saved tower.bitmodel" } else { "Not saved" });
        }
        if fx::button(row(26.0), "Save OBJ + glTF", true) {
            let obj = modeling::export_obj(&self.file, "tower.mtl", "", 0.0);
            let ok = files::write(files::save_path("tower.obj"), &obj.obj)
                && files::write(files::save_path("tower.mtl"), &obj.mtl)
                && files::write_bytes(files::save_path("tower.glb"), &modeling::export_glb(&self.file));
            self.edited(if ok { "Saved tower.obj and tower.glb" } else { "Not saved" });
        }
        if fx::button(row(26.0), "Reset", true) {
            self.file = make_tower();
            self.selected.clear();
            self.edited("Reset");
        }
        fx::label(row(18.0), &self.status, Align::Left);
    }

    fn draw_nodes(&mut self) {
        let inside = fx::panel(Rect::new(screen::width() - 212.0, 8.0, 204.0, screen::height() - 16.0), "Nodes");
        let items: Vec<TreeItem> = self
            .file
            .nodes
            .iter()
            .map(|n| {
                let mut depth = 0;
                let mut p = n.parent;
                while p >= 0 {
                    depth += 1;
                    p = self.file.nodes[p as usize].parent;
                }
                TreeItem::new(n.name.clone(), depth)
            })
            .collect();
        let change = fx::tree_view(Rect::new(inside.x, inside.y, inside.width, 120.0), &mut self.node, &items, &mut self.tree_open, &mut self.tree_scroll, true);
        if let Some(m) = change.moved {
            if modeling::set_parent(&mut self.file, m.from as i32, m.to.map_or(-1, |t| t as i32)) {
                let label = &items[m.from].label;
                self.node = usize::try_from(self.file.find_node(label)).ok();
                self.edited(&format!("Moved {label}"));
            }
        }
        // The chosen node's material, or the paint when it has none.
        let chosen = self.node.unwrap_or(0).min(self.file.nodes.len() - 1);
        let mesh = self.file.nodes[chosen].mesh.clone();
        let material = self.file.meshes.entry(mesh).or_default().material.clone();
        let words = if material.is_empty() { "Paint".to_string() } else { format!("Material {material}") };
        fx::label(Rect::new(inside.x, inside.y + 128.0, inside.width, 18.0), &words, Align::Left);
        let color = if material.is_empty() { &mut self.paint } else { &mut self.file.materials.entry(material).or_default().tint };
        let swatches = [colors::GOLD, Color::hex(0xC8BCA8), Color::hex(0xB04A3A), Color::hex(0x3A7BD5), colors::WHITE, colors::BLACK];
        if fx::color_picker(Rect::new(inside.x, inside.y + 150.0, inside.width, inside.bottom() - inside.y - 150.0), color, &swatches, true) {
            self.rebuild();
        }
    }
}

impl Game for ModelingExample {
    fn start(&mut self) {
        self.rebuild();
        fx::set_palette(fx::modena_with(Color::hex(0x3C3F41), Color::hex(0x0096C9)));
        lighting3d::set_sun(vec3(-0.5, -1.0, -0.3), colors::WHITE, 0.8);
        lighting3d::set_ambient(Color::hex(0x404858));
    }

    fn update(&mut self) {
        if input::key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        self.time += time::delta() as f32;
        let mouse = input::mouse();
        if !Self::view().contains(mouse) {
            return;
        }
        self.distance = (self.distance - input::mouse_wheel() * 0.5).clamp(3.0, 20.0);
        if input::mouse_down(MouseButton::Right) {
            let delta = input::mouse_delta();
            self.yaw -= delta.x * 0.01;
            self.pitch = (self.pitch + delta.y * 0.01).clamp(-1.4, 1.4);
        }
        if input::mouse_pressed(MouseButton::Left) {
            let camera = self.camera();
            let world = modeling::pose(&self.file, "", 0.0)[0];
            let tower = self.tower().clone();
            self.selected = match modeling::raycast(&tower, &world, camera.ray_origin(mouse), camera.ray(mouse)) {
                None => Faces::new(),
                Some(hit) if input::key_down(Key::LeftShift) => modeling::faces_facing(&tower, modeling::face_normal(&tower, hit.face), 5.0),
                Some(hit) => vec![hit.face],
            };
        }
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x2B2B2B));
        model::set_camera(self.camera());
        model::draw(&Model3D { source: self.model.clone(), animation: "wave".into(), time: self.time, ..Default::default() });

        // The floor grid and the axes.
        for i in -5..=5 {
            let color = if i == 0 { Color::hex(0x707070) } else { Color::hex(0x4A4A4A) };
            let i = i as f32;
            model::draw_line(Line3D { from: vec3(i, 0.0, -5.0), to: vec3(i, 0.0, 5.0), color, ..Default::default() });
            model::draw_line(Line3D { from: vec3(-5.0, 0.0, i), to: vec3(5.0, 0.0, i), color, ..Default::default() });
        }
        for (to, color) in [(vec3(1.0, 0.0, 0.0), colors::RED), (vec3(0.0, 1.0, 0.0), colors::LIME), (vec3(0.0, 0.0, 1.0), colors::BLUE)] {
            model::draw_line(Line3D { from: Vec3::ZERO, to, color, width: 2.0, on_top: true });
        }

        // The tower's edges and the selection.
        let world = modeling::pose(&self.file, "", 0.0)[0];
        let tower = self.tower().clone();
        let at = |v: u32| world.transform_point(tower.vertices[v as usize].position);
        if self.wireframe {
            for t in tower.indices.chunks_exact(3) {
                for k in 0..3 {
                    model::draw_line(Line3D { from: at(t[k]), to: at(t[(k + 1) % 3]), color: Color::new(0.0, 0.0, 0.0, 0.5), ..Default::default() });
                }
            }
        }
        for v in modeling::corners(&tower, &self.selected) {
            model::draw_point(Point3D { position: at(v), color: colors::ORANGE, on_top: true, ..Default::default() });
        }

        self.draw_panel();
        self.draw_nodes();
        text::draw("Left click: pick  Shift: same side  Right drag: orbit  Wheel: zoom", vec2(208.0, 8.0), &TextStyle { shadow: colors::BLACK, ..Default::default() });
    }
}

fn main() {
    let game = ModelingExample {
        file: make_tower(),
        model: Model::default(),
        selected: Faces::new(),
        yaw: 0.7,
        pitch: 0.45,
        distance: 7.0,
        time: 0.0,
        wireframe: true,
        orthographic: false,
        status: String::new(),
        node: Some(0),
        tree_scroll: 0,
        tree_open: Vec::new(),
        paint: colors::GOLD,
    };
    let config = Config { title: "BitMotor - 15 Modeling".into(), width: 960, height: 540, integer_scaling: false, tick_rate: 0, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
