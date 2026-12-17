//! 12_3D: a robot from a .bitmodel walks in a circle on a floor of meshes made in
//! code, lit by the sun, the ambient and three coloured point lights, with linear colour and bloom.
//! Left/Right orbit the camera, Up/Down zoom. Space: banded lighting. W: the robot waves. Esc quits.
use bitmotor::math::{Mat4, Quat, Vec2, Vec3, PI};
use bitmotor::render::lighting;
use bitmotor::render::model::{self, lighting3d, Camera3D, Material, Mesh, Model, Model3D, PointLight3D};
use bitmotor::*;

struct ThreeD {
    robot: Model,
    floor: Model,
    pillar: Model,
    ball: Model,
    lamp: Model,
    hanging: Model,
    time: f32,
    angle: f32,
    distance: f32,
    waving: bool,
    step_flash: f32,
}

fn tinted(mesh: Mesh, tint: Color) -> Model {
    Model::from_mesh(&mesh, Material { tint, ..Default::default() })
}

impl Game for ThreeD {
    fn start(&mut self) {
        self.robot = Model::load("12_3D/Assets/robot.bitmodel");
        self.floor = tinted(Mesh::plane(Vec2::new(18.0, 18.0)), Color::hex(0x5A6070));
        self.pillar = tinted(Mesh::cylinder(0.35, 2.4, 12), Color::hex(0xC8B89A));
        self.ball = tinted(Mesh::sphere(0.5, 20), Color::hex(0xE05A4A));
        self.lamp = Model::from_mesh(&Mesh::sphere(0.12, 8), Material { emission: 2.0, unlit: true, ..Default::default() });
        self.hanging = tinted(Mesh::cube(Vec3::splat(0.2)), colors::GOLD);
        lighting::set_bloom(0.6, 0.9);
        lighting3d::set_sun(Vec3::new(-0.5, -1.0, -0.4), Color::hex(0xFFF0D8), 0.55);
        lighting3d::set_ambient(Color::hex(0x343A50));
    }

    fn update(&mut self) {
        use input::{key_down, key_pressed, Key};
        if key_pressed(Key::Escape) {
            quit();
        }
        let dt = time::delta();
        if key_down(Key::Left) {
            self.angle -= 1.5 * dt;
        }
        if key_down(Key::Right) {
            self.angle += 1.5 * dt;
        }
        if key_down(Key::Up) {
            self.distance = (self.distance - 6.0 * dt).max(4.0);
        }
        if key_down(Key::Down) {
            self.distance = (self.distance + 6.0 * dt).min(18.0);
        }
        if key_pressed(Key::Space) {
            lighting::set_stepped(!lighting::stepped());
        }
        if key_pressed(Key::W) {
            self.waving = !self.waving;
        }
        let before = self.time;
        self.time += dt;
        if !self.waving && self.robot.animation("walk").fired("step", before, self.time) {
            self.step_flash = 0.15;
        }
        self.step_flash = (self.step_flash - dt).max(0.0);
    }

    fn draw(&mut self) {
        screen::clear(Color::hex(0x10121C));
        let (a, d) = (self.angle, self.distance);
        model::set_camera(Camera3D { position: Vec3::new(a.sin() * d, d * 0.55, a.cos() * d), target: Vec3::new(0.0, 1.0, 0.0), ..Default::default() });
        model::draw(&Model3D { source: self.floor.clone(), ..Default::default() });
        for i in 0..4 {
            let a = PI / 4.0 + i as f32 * PI / 2.0;
            model::draw(&Model3D { source: self.pillar.clone(), position: Vec3::new(a.cos() * 6.0, 1.2, a.sin() * 6.0), ..Default::default() });
        }
        model::draw(&Model3D { source: self.ball.clone(), position: Vec3::new(0.0, 0.5, 0.0), ..Default::default() });

        // The robot walks around the ball, facing where it goes (it looks down -Z).
        let around = if self.waving { 0.0 } else { self.time * 0.5 };
        let at = Vec3::new(around.cos() * 3.0, 0.0, around.sin() * 3.0);
        let facing = Quat::look_rotation(Vec3::new(-around.sin(), 0.0, around.cos()), Vec3::new(0.0, 1.0, 0.0));
        let animation = if self.waving { "wave" } else { "walk" };
        model::draw(&Model3D { source: self.robot.clone(), position: at, rotation: facing, animation: animation.into(), time: self.time, ..Default::default() });
        if let Some(hand) = self.robot.socket("hand", animation, self.time) {
            let placed = Mat4::transform(at, facing, Vec3::splat(1.0)) * hand;
            model::draw(&Model3D { source: self.hanging.clone(), position: placed.transform_point(Vec3::new(0.0, -0.1, 0.0)), ..Default::default() });
        }

        // Three lights circling, each with a small glowing bulb.
        let tints = [Color::hex(0xFF5040), Color::hex(0x40FF90), Color::hex(0x4080FF)];
        for (i, tint) in tints.into_iter().enumerate() {
            let a = self.time * 0.7 + i as f32 * 2.0 * PI / 3.0;
            let p = Vec3::new(a.cos() * 5.0, 1.5, a.sin() * 5.0);
            model::draw_light(PointLight3D { position: p, radius: 6.0, color: tint, intensity: 1.6 });
            model::draw(&Model3D { source: self.lamp.clone(), position: p, tint, ..Default::default() });
        }

        let help = format!(
            "Arrows: camera  Space: bands ({})  W: {}",
            if lighting::stepped() { "on" } else { "off" },
            if self.waving { "walk" } else { "wave" }
        );
        text::draw(&help, math::vec2(8.0, 8.0), &TextStyle { shadow: colors::BLACK, ..Default::default() });
        if self.step_flash > 0.0 {
            ui::circle(math::vec2(screen::width() - 16.0, 16.0), 5.0, colors::AMBER, render::Layer::Hud, 0.0);
        }
    }
}

fn main() {
    let game = ThreeD {
        robot: Model::default(),
        floor: Model::default(),
        pillar: Model::default(),
        ball: Model::default(),
        lamp: Model::default(),
        hanging: Model::default(),
        time: 0.0,
        angle: 0.6,
        distance: 9.0,
        waving: false,
        step_flash: 0.0,
    };
    set_source_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples"));
    let config = Config { title: "BitMotor - 12 3D".into(), width: 640, height: 360, integer_scaling: false, linear_color: true, tick_rate: 0, ..Default::default() };
    std::process::exit(run(config, game));
}
