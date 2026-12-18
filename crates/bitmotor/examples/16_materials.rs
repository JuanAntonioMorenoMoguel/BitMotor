//! 16_Materials: physically based materials (metal/roughness, as glTF) for realistic models.
//! - Two rows of spheres: plastic (top) and gold (bottom), from glossy on the left to rough on the right.
//! - A tiled floor whose colour, normal and roughness maps are made in code: the grout is sunk and matte, the
//!   tiles are bevelled and shiny. The normal map needs no tangents in the mesh.
//! - A warm point light circles the spheres; the scene goes through the filmic (ACES) tone curve with
//!   Config::linear_color, the way realistic 3D wants it.
//! Right drag orbits, the wheel zooms. P: physical materials on/off (off: the plain lighting of before).
//! T: filmic or soft tone curve. Up/Down: exposure. Esc quits.
use bitmotor::input::{self, Key, MouseButton};
use bitmotor::prelude::*;
use bitmotor::render::model::{self, lighting3d, Camera3D, Material, Mesh, Model, Model3D, PointLight3D};
use bitmotor::render::{lighting, Filter, ToneMap};

const TILE_SIZE: i32 = 256;
const TILES: i32 = 4;
const BEVEL: i32 = 7;
const GROUT: i32 = 3;

/// 0 in the grout, rising over the bevel to 1 on the tile.
fn height(x: i32, y: i32) -> f32 {
    let cell = TILE_SIZE / TILES;
    let px = x.rem_euclid(TILE_SIZE) % cell;
    let py = y.rem_euclid(TILE_SIZE) % cell;
    let edge = px.min(py).min(cell - 1 - px).min(cell - 1 - py) - GROUT;
    if edge < 0 { 0.0 } else { ((edge + 1) as f32 / BEVEL as f32).min(1.0) }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

struct FloorMaps {
    colour: Texture,
    normal: Texture,
    metal_rough: Texture,
}

fn make_floor() -> FloorMaps {
    let (mut colour, mut normal, mut metal_rough) = (Vec::new(), Vec::new(), Vec::new());
    let cell = TILE_SIZE / TILES;
    for y in 0..TILE_SIZE {
        for x in 0..TILE_SIZE {
            let h = height(x, y);
            // Each tile a slightly different shade (a fixed pattern, no random numbers).
            let tile = (x / cell) * 7 + (y / cell) * 13;
            let shade = 0.85 + 0.15 * (tile % 5) as f32 / 4.0;
            let c = if h > 0.0 { Color::new(0.52 * shade, 0.47 * shade, 0.42 * shade, 1.0) } else { Color::new(0.16, 0.15, 0.14, 1.0) };
            colour.extend([byte(c.r), byte(c.g), byte(c.b), 255]);
            // Slopes of the height: x to the right, green up (rows grow downwards).
            let dx = (height(x + 1, y) - height(x - 1, y)) * 1.5;
            let dy = (height(x, y + 1) - height(x, y - 1)) * 1.5;
            let n = vec3(-dx, dy, 1.0).normalize();
            normal.extend([byte(n.x * 0.5 + 0.5), byte(n.y * 0.5 + 0.5), byte(n.z * 0.5 + 0.5), 255]);
            metal_rough.extend([0, byte(if h > 0.0 { 0.3 } else { 0.95 }), 0, 255]);
        }
    }
    let size = TILE_SIZE as u32;
    FloorMaps {
        colour: Texture::from_pixels(size, size, colour, Filter::Linear),
        normal: Texture::from_pixels(size, size, normal, Filter::Linear),
        metal_rough: Texture::from_pixels(size, size, metal_rough, Filter::Linear),
    }
}

/// A plane whose UVs repeat `repeat` times.
fn tiled_plane(size: f32, repeat: f32) -> Mesh {
    let plane = Mesh::plane(vec2(size, size));
    let mut vertices = plane.vertices().to_vec();
    for v in &mut vertices {
        v.uv = v.uv * repeat;
    }
    Mesh::new(vertices, plane.indices().to_vec())
}

#[derive(Default)]
struct MaterialsExample {
    looks: Vec<Material>,
    floor_look: Material,
    sphere: Mesh,
    floor_mesh: Mesh,
    spheres: Vec<Model>,
    floor: Model,
    lamp: Model,
    yaw: f32,
    pitch: f32,
    distance: f32,
    time: f32,
    physical: bool,
}

impl MaterialsExample {
    fn build(&mut self) {
        self.spheres = self
            .looks
            .iter()
            .map(|look| {
                let mut m = look.clone();
                if !self.physical {
                    m.metallic = 0.0;
                    m.roughness = 1.0;
                }
                Model::from_mesh(&self.sphere, m)
            })
            .collect();
        let mut f = self.floor_look.clone();
        if !self.physical {
            f.normal_map = Texture::default();
            f.metal_rough_map = Texture::default();
            f.roughness = 1.0;
        }
        self.floor = Model::from_mesh(&self.floor_mesh, f);
    }
}

impl Game for MaterialsExample {
    fn start(&mut self) {
        self.sphere = Mesh::sphere(0.42, 48);
        self.floor_mesh = tiled_plane(12.0, 6.0);
        let maps = make_floor();
        for row in 0..2 {
            for i in 0..5 {
                self.looks.push(Material {
                    tint: if row == 0 { Color::hex(0xC23B30) } else { Color::hex(0xF2C14E) },
                    metallic: if row == 0 { 0.0 } else { 1.0 },
                    roughness: 0.08 + 0.23 * i as f32,
                    ..Default::default()
                });
            }
        }
        self.floor_look = Material { image: maps.colour, roughness: 1.0, normal_map: maps.normal, metal_rough_map: maps.metal_rough, ..Default::default() };
        self.lamp = Model::from_mesh(&Mesh::sphere(0.08, 12), Material { tint: Color::hex(0xFFC890), emission: 3.0, unlit: true, ..Default::default() });
        self.build();
        lighting::set_tone_map(ToneMap::Filmic);
        lighting::set_exposure(1.0);
        lighting::set_bloom(0.25, 1.6);
        lighting3d::set_sun(vec3(-0.4, -1.0, -0.6), Color::hex(0xFFF2E0), 1.6);
        lighting3d::set_ambient(Color::hex(0x3A4252));
    }

    fn update(&mut self) {
        if input::key_pressed(Key::Escape) {
            bitmotor::quit();
        }
        self.time += time::delta() as f32;
        self.distance = (self.distance - input::mouse_wheel() * 0.5).clamp(3.0, 16.0);
        if input::mouse_down(MouseButton::Right) {
            self.yaw -= input::mouse_delta().x * 0.01;
            self.pitch = (self.pitch + input::mouse_delta().y * 0.01).clamp(0.05, 1.4);
        }
        if input::key_pressed(Key::P) {
            self.physical = !self.physical;
            self.build();
        }
        if input::key_pressed(Key::T) {
            lighting::set_tone_map(if lighting::tone() == ToneMap::Filmic { ToneMap::Soft } else { ToneMap::Filmic });
        }
        if input::key_pressed(Key::Up) {
            lighting::set_exposure(lighting::exposure() * 1.25);
        }
        if input::key_pressed(Key::Down) {
            lighting::set_exposure(lighting::exposure() / 1.25);
        }
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x1A1E28));
        let target = vec3(0.0, 0.9, 0.0);
        let (yaw, pitch) = (self.yaw, self.pitch);
        let offset = vec3(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
        model::set_camera(Camera3D { position: target + offset * self.distance, target, fov: 45.0, ..Default::default() });
        model::draw(&Model3D { source: self.floor.clone(), ..Default::default() });
        for (k, sphere) in self.spheres.iter().enumerate() {
            let x = ((k % 5) as f32 - 2.0) * 1.05;
            let y = if k < 5 { 1.55 } else { 0.5 };
            model::draw(&Model3D { source: sphere.clone(), position: vec3(x, y, 0.0), ..Default::default() });
        }
        let t = self.time * 0.7;
        let light = vec3(t.cos() * 3.2, 1.4, t.sin() * 1.8 + 1.0);
        model::draw_light(PointLight3D { position: light, radius: 5.0, color: Color::hex(0xFFC890), intensity: 2.5 });
        model::draw(&Model3D { source: self.lamp.clone(), position: light, ..Default::default() });
        let words = format!(
            "P: physical {}   T: {} tone   Up/Down: exposure {:.2}   right drag: orbit",
            if self.physical { "on" } else { "off" },
            if lighting::tone() == ToneMap::Filmic { "filmic" } else { "soft" },
            lighting::exposure()
        );
        text::draw(&words, vec2(8.0, 8.0), &TextStyle { shadow: colors::BLACK, ..Default::default() });
    }
}

fn main() {
    let game = MaterialsExample { yaw: 0.35, pitch: 0.32, distance: 7.0, physical: true, ..Default::default() };
    let config = Config { title: "BitMotor - 16 Materials".into(), width: 960, height: 540, integer_scaling: false, linear_color: true, tick_rate: 0, ..Default::default() };
    std::process::exit(bitmotor::run(config, game));
}
