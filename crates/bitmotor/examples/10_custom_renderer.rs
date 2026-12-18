//! 10_CustomRenderer: a game that draws its own way, on the GPU, with its own shaders (shaders/trails.wgsl).
//! - 600 circles bounce around. They live in a storage buffer and are drawn in one instanced draw: the
//!   vertex shader builds each quad from the vertex index, the fragment shader cuts the circle by its distance.
//! - They leave trails: two HDR targets that swap every frame (PingPong). Each frame starts with last frame,
//!   a little darker (its own uniform), and adds the circles on top.
//! - The composite brings the HDR trails onto the screen with a tone curve; its exposure is a global
//!   (set_global) that every shader can read. BitMotor's 2D text is drawn on top with Frame::draw_2d.
//! - Hold the mouse to pull the circles. F1 opens the debug panel (egui): the trails and the exposure. Esc quits.
use bitmotor::math::{Random, Vec2, Vec4};
use bitmotor::render::gpu::*;
use bitmotor::render::Filter;
use bitmotor::services::Service;
use bitmotor::*;

/// Loaded from the file, so editing it while the example runs (a debug build) reloads it.
const SHADERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/shaders/trails.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Bubble {
    position: [f32; 2],
    radius: f32,
    unused: f32,
    tint: [f32; 4],
}

#[derive(Default)]
struct TrailsRenderer {
    circles: Pipeline,
    fade: Pipeline,
    composite: Pipeline,
    buffer: Buffer,
    trails: PingPong,
    count: u32,
    keep: f32,
}

impl Service for TrailsRenderer {}

impl CustomRenderer for TrailsRenderer {
    fn init(&mut self) {
        self.keep = 0.92;
        self.buffer = Buffer::new(BufferUsage::Storage, 1 << 16);
        self.trails = PingPong::new(TargetFormat::Rgba16F, 1.0, Filter::Linear);
        let stage = |s, e| Shader::load_entry(SHADERS, s, e);
        self.circles = Pipeline::new(&PipelineInfo {
            vertex: stage(ShaderStage::Vertex, "circle_vertex"),
            fragment: stage(ShaderStage::Fragment, "circle_fragment"),
            targets: vec![TargetFormat::Rgba16F],
            blending: Blend::Additive,
            ..Default::default()
        });
        self.fade = Pipeline::new(&PipelineInfo {
            vertex: Shader::fullscreen(),
            fragment: stage(ShaderStage::Fragment, "fade_fragment"),
            targets: vec![TargetFormat::Rgba16F],
            blending: Blend::None,
            ..Default::default()
        });
        self.composite = Pipeline::new(&PipelineInfo {
            vertex: Shader::fullscreen(),
            fragment: stage(ShaderStage::Fragment, "composite_fragment"),
            targets: vec![TargetFormat::Rgba8],
            blending: Blend::None,
            ..Default::default()
        });
    }

    fn render(&mut self, frame: &mut Frame) {
        // Last frame's trails, darker, then the circles added on top.
        frame.begin(self.trails.current(), Some(colors::BLACK));
        frame.bind_target(0, self.trails.previous());
        frame.push_value(1, &[self.keep, 0.0, 0.0, 0.0]);
        frame.fullscreen(&self.fade);
        frame.bind(&self.circles);
        frame.bind_storage(0, &self.buffer);
        frame.draw(6, self.count, 0, 0);
        frame.end();

        // Onto the screen, and BitMotor's text over it.
        let screen = frame.screen();
        frame.begin(&screen, None);
        frame.bind_target(0, self.trails.current());
        frame.fullscreen(&self.composite);
        frame.draw_2d();
        frame.end();
        self.trails.swap();
    }
}

struct Example {
    circles: Vec<Bubble>,
    velocities: Vec<Vec2>,
    random: Random,
    exposure: f32,
}

impl Game for Example {
    fn start(&mut self) {
        let size = screen::size();
        for _ in 0..600 {
            let position = [self.random.range(0.0, size.x), self.random.range(0.0, size.y)];
            let radius = self.random.range(2.0, 5.0);
            let tint = Color::hex(0x30E0FF).lerp(Color::hex(0xFF40C0), self.random.unit()); // cyan to pink
            self.circles.push(Bubble { position, radius, unused: 0.0, tint: [tint.r, tint.g, tint.b, 0.5] });
            // In the same order as the C++ example (GCC evaluates operator* from the right).
            let speed = self.random.range(30.0, 120.0);
            self.velocities.push(self.random.direction() * speed);
        }
    }

    fn update(&mut self) {
        if input::key_pressed(input::Key::Escape) {
            quit();
        }
        let dt = time::delta();
        let size = screen::size();
        let pulling = input::mouse_down(input::MouseButton::Left);
        let mouse = input::mouse();
        for (c, v) in self.circles.iter_mut().zip(&mut self.velocities) {
            let mut p = Vec2::new(c.position[0], c.position[1]);
            if pulling {
                *v += (mouse - p).normalize() * 400.0 * dt;
            }
            p += *v * dt;
            if p.x < 0.0 || p.x > size.x {
                v.x = -v.x;
                p.x = p.x.clamp(0.0, size.x);
            }
            if p.y < 0.0 || p.y > size.y {
                v.y = -v.y;
                p.y = p.y.clamp(0.0, size.y);
            }
            c.position = [p.x, p.y];
        }
    }

    fn draw(&mut self) {
        let renderer = services::get::<TrailsRenderer>();
        let mut r = renderer.borrow_mut();
        r.buffer.upload_slice(&self.circles, 0);
        r.count = self.circles.len() as u32;
        set_global(0, Vec4::new(self.exposure, 0.0, 0.0, 0.0));
        // Text drawn by BitMotor, on top of the custom frame.
        let line = format!("{} circles, one draw. Hold the mouse to pull. F1: debug panel", self.circles.len());
        text::draw(&line, math::vec2(8.0, 8.0), &TextStyle { shadow: colors::BLACK, ..Default::default() });
    }

    fn debug_panel(&mut self, ctx: &egui::Context) {
        let renderer = services::get::<TrailsRenderer>();
        let mut r = renderer.borrow_mut();
        egui::Window::new("10_CustomRenderer").default_width(280.0).show(ctx, |ui| {
            ui.add(egui::Slider::new(&mut r.keep, 0.0..=0.99).text("Trails"));
            ui.add(egui::Slider::new(&mut self.exposure, 0.2..=5.0).text("Exposure"));
            ui.label(format!("{:.0} FPS", 1.0 / time::real_delta().max(1e-6)));
        });
    }
}

fn main() {
    let game = Example { circles: Vec::new(), velocities: Vec::new(), random: Random::new(7), exposure: 1.5 };
    std::process::exit(run_with_renderer(
        Config { title: "BitMotor - 10 CustomRenderer".into(), width: 640, height: 360, integer_scaling: false, ..Default::default() },
        game,
        TrailsRenderer::default(),
    ));
}
