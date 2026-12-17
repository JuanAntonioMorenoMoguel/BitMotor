//! 10_CustomRenderer in Rust: 600 circles in a storage buffer, one instanced draw, HDR trails in a PingPong,
//! a compute pass that makes them pulse, a composite onto the screen and BitMotor's sprites on top (draw_2d).
//! Hold the mouse to pull the circles. Esc quits.
use bitmotor_core::math::{vec2, Random, Vec2, Vec4};
use bitmotor_core::render::gpu::*;
use bitmotor_core::render::{sprite, Filter, Layer, Sprite2D, Texture};
use bitmotor_core::services::Service;
use bitmotor_core::*;

const SHADERS: &str = include_str!("shaders/trails.wgsl");
const PULSE: &str = include_str!("shaders/pulse.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Bubble {
    position: [f32; 2],
    radius: f32,
    base: f32,
    tint: [f32; 4],
}

#[derive(Default)]
struct TrailsRenderer {
    circles: Pipeline,
    fade: Pipeline,
    composite: Pipeline,
    pulse: ComputePipeline,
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
        let stage = |s, e| Shader::from_wgsl_entry(SHADERS, s, e, "trails.wgsl");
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
        self.pulse = ComputePipeline::new(&Shader::from_wgsl(PULSE, ShaderStage::Compute, "pulse.wgsl"));
    }

    fn render(&mut self, frame: &mut Frame) {
        frame.begin_compute(&[&self.buffer], &[]);
        frame.bind_compute(&self.pulse);
        frame.dispatch(self.count.div_ceil(64), 1, 1);
        frame.end();

        frame.begin(self.trails.current(), Some(colors::BLACK));
        frame.bind_target(0, self.trails.previous());
        frame.push_value(1, &[self.keep, 0.0, 0.0, 0.0]);
        frame.fullscreen(&self.fade);
        frame.bind(&self.circles);
        frame.bind_storage(0, &self.buffer);
        frame.draw(6, self.count, 0, 0);
        frame.end();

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
    dot: Texture,
}

impl Game for Example {
    fn start(&mut self) {
        let size = screen::size();
        for _ in 0..600 {
            let tint = Color::hex(0x30E0FF).lerp(Color::hex(0xFF40C0), self.random.unit());
            let radius = self.random.range(2.0, 5.0);
            self.circles.push(Bubble {
                position: [self.random.range(0.0, size.x), self.random.range(0.0, size.y)],
                radius,
                base: radius,
                tint: [tint.r, tint.g, tint.b, 0.5],
            });
            let d = self.random.direction() * self.random.range(30.0, 120.0);
            self.velocities.push(d);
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
        set_global(0, Vec4::new(1.5, 0.0, 0.0, 0.0));
        let scale = screen::pixel_size().x / screen::size().x.max(1.0);
        set_global(1, Vec4::new(scale, 0.0, 0.0, 0.0));
        // A sprite drawn by BitMotor, on top of the custom frame.
        sprite::draw(&Sprite2D { region: self.dot.full(vec2(4.0, 4.0)), position: vec2(16.0, 16.0), scale: Vec2::splat(2.0), layer: Layer::Hud, color: colors::AMBER, ..Default::default() });
    }
}

fn main() {
    let dot = Texture::from_pixels(8, 8, vec![255; 256], Filter::Nearest);
    let game = Example { circles: Vec::new(), velocities: Vec::new(), random: Random::new(7), dot };
    std::process::exit(run_with_renderer(
        Config { title: "BitMotor - 10 CustomRenderer".into(), width: 640, height: 360, ..Default::default() },
        game,
        TrailsRenderer::default(),
    ));
}
