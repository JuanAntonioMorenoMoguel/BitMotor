//! 11_Compute: the GPU does the work, not only the drawing. Compute shaders (shaders/compute.wgsl) run in a
//! compute pass of the CustomRenderer's frame:
//! - simulate moves 65536 particles that live in a storage buffer on the GPU. The CPU only fills it once;
//!   every frame the shader reads and writes it, and the draw that follows reads the same buffer.
//! - background writes the HDR scene's pixels directly (a storage texture), before the particles are added.
//! - Hold the mouse to pull the particles. Esc quits.
use bitmotor::input::{self, Key, MouseButton};
use bitmotor::math::{Random, Vec2, Vec4};
use bitmotor::render::gpu::*;
use bitmotor::render::Filter;
use bitmotor::services::Service;
use bitmotor::*;

/// Loaded from the file, so editing it while the example runs (a debug build) reloads it.
const SHADERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/shaders/compute.wgsl");
const COUNT: u32 = 65536;

/// As the shaders read it from the storage buffer (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Particle {
    position: [f32; 2],
    velocity: [f32; 2],
    tint: [f32; 4],
}

#[derive(Default)]
struct ComputeRenderer {
    simulate: ComputePipeline,
    background: ComputePipeline,
    particles: Pipeline,
    composite: Pipeline,
    buffer: Buffer,
    scene: Target,
    pull: Vec4,
}

impl Service for ComputeRenderer {}

impl CustomRenderer for ComputeRenderer {
    fn init(&mut self) {
        let stage = |s, e| Shader::load_entry(SHADERS, s, e);
        self.buffer = Buffer::new(BufferUsage::Storage, COUNT as usize * std::mem::size_of::<Particle>());
        self.scene = Target::screen_sized(TargetFormat::Rgba16F, 1.0, Filter::Linear);
        self.simulate = ComputePipeline::new(&stage(ShaderStage::Compute, "simulate"));
        self.background = ComputePipeline::new(&stage(ShaderStage::Compute, "background"));
        self.particles = Pipeline::new(&PipelineInfo {
            vertex: stage(ShaderStage::Vertex, "particle_vertex"),
            fragment: stage(ShaderStage::Fragment, "particle_fragment"),
            targets: vec![TargetFormat::Rgba16F],
            blending: Blend::Additive,
            ..Default::default()
        });
        self.composite = Pipeline::new(&PipelineInfo {
            vertex: Shader::fullscreen(),
            fragment: stage(ShaderStage::Fragment, "composite_fragment"),
            targets: vec![TargetFormat::Rgba8],
            blending: Blend::None,
            ..Default::default()
        });

        // The particles start in a ring; from now on only the GPU touches them.
        let mut random = Random::new(11);
        let centre = screen::size() * 0.5;
        let start: Vec<Particle> = (0..COUNT)
            .map(|_| {
                let direction = random.direction();
                let position = centre + direction * random.range(60.0, 160.0);
                let velocity = Vec2::new(-direction.y, direction.x) * random.range(20.0, 60.0);
                let tint = Color::hex(0xFFA030).lerp(Color::hex(0x40C0FF), random.unit());
                Particle { position: [position.x, position.y], velocity: [velocity.x, velocity.y], tint: [tint.r, tint.g, tint.b, 0.35] }
            })
            .collect();
        self.buffer.upload_slice(&start, 0);
    }

    fn render(&mut self, frame: &mut Frame) {
        frame.begin_compute(&[&self.buffer], &[]);
        frame.bind_compute(&self.simulate);
        frame.push_value(1, &[self.pull.x, self.pull.y, self.pull.z, self.pull.w]);
        frame.dispatch(COUNT.div_ceil(64), 1, 1);
        frame.end();

        frame.begin_compute(&[], &[&self.scene]);
        frame.bind_compute(&self.background);
        frame.dispatch(self.scene.width().div_ceil(8), self.scene.height().div_ceil(8), 1);
        frame.end();

        frame.begin(&self.scene, None); // keeps what the compute shader wrote
        frame.bind(&self.particles);
        frame.bind_storage(0, &self.buffer);
        frame.draw(6, COUNT, 0, 0);
        frame.end();

        let screen = frame.screen();
        frame.begin(&screen, None);
        frame.bind_target(0, &self.scene);
        frame.fullscreen(&self.composite);
        frame.draw_2d();
        frame.end();
    }
}

struct ComputeExample;

impl Game for ComputeExample {
    fn update(&mut self) {
        if input::key_pressed(Key::Escape) {
            quit();
        }
        let mouse = input::mouse();
        let strength = if input::mouse_down(MouseButton::Left) { 1.0 } else { 0.0 };
        services::get::<ComputeRenderer>().borrow_mut().pull = Vec4::new(mouse.x, mouse.y, strength, COUNT as f32);
    }

    fn draw(&mut self) {
        let line = format!("{COUNT} particles moved by a compute shader. Hold the mouse to pull.");
        text::draw(&line, math::vec2(8.0, 8.0), &TextStyle { shadow: colors::BLACK, ..Default::default() });
    }
}

fn main() {
    let config = Config { title: "BitMotor - 11 Compute".into(), width: 640, height: 360, integer_scaling: false, tick_rate: 0, ..Default::default() };
    std::process::exit(run_with_renderer(config, ComputeExample, ComputeRenderer::default()));
}
