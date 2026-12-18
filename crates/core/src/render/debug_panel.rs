//! The debug panel: egui over the game, opened with F1 (or --debug on the command line). The game fills it
//! in Game::debug_panel and Scene::debug_panel:
//!     fn debug_panel(&mut self, ctx: &egui::Context) {
//!         egui::Window::new("Game").show(ctx, |ui| { ui.add(egui::Slider::new(&mut self.speed, 0.0..=10.0)); });
//!     }
//! While the mouse is over it or it has the keyboard focus, the game does not see those events.
//! It is drawn on the window, over everything (screenshots do not show it).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

struct Gpu {
    pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    locals: wgpu::Buffer,
    locals_bind: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    textures: HashMap<egui::TextureId, (wgpu::Texture, wgpu::BindGroup)>,
    vertices: Option<(wgpu::Buffer, u64)>,
    indices: Option<(wgpu::Buffer, u64)>,
}

struct State {
    open: bool,
    context: egui::Context,
    input: Option<egui_winit::State>,
    window: Option<Arc<Window>>,
    /// What the last build produced, for the next render.
    built: Option<(Vec<egui::ClippedPrimitive>, f32)>,
    /// Texture changes not on the GPU yet: they pile up until a frame draws the panel.
    textures: egui::TexturesDelta,
    gpu: Option<Gpu>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        open: false,
        context: egui::Context::default(),
        input: None,
        window: None,
        built: None,
        textures: egui::TexturesDelta::default(),
        gpu: None,
    });
}

pub fn open() -> bool {
    STATE.with(|s| s.borrow().open)
}

pub fn set_open(open: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.open = open;
        if !open {
            s.built = None;
        }
    });
}

pub(crate) mod detail {
    use super::*;

    /// With the window (None: it closed).
    pub fn attach(window: Option<Arc<Window>>, max_texture_side: usize) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.built = None;
            s.gpu = None;
            // A new context sends its font texture again, for the new GPU.
            s.textures.clear();
            s.context = egui::Context::default();
            s.input = window.as_ref().map(|w| {
                let context = s.context.clone();
                egui_winit::State::new(context, egui::ViewportId::ROOT, w.as_ref(), Some(w.scale_factor() as f32), None, Some(max_texture_side))
            });
            s.window = window;
        });
    }

    /// Every window event goes here first: true if the panel takes it (the game should not see it).
    pub fn event(event: &WindowEvent) -> bool {
        if let WindowEvent::KeyboardInput { event: key, .. } = event {
            if key.physical_key == PhysicalKey::Code(KeyCode::F1) && key.state == ElementState::Pressed && !key.repeat {
                set_open(!open());
            }
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let s = &mut *s;
            let (true, Some(input), Some(window)) = (s.open, &mut s.input, &s.window) else { return false };
            let response = input.on_window_event(window, event);
            let mouse = matches!(event, WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. });
            let keyboard = matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_));
            response.consumed
                || (mouse && s.context.egui_wants_pointer_input())
                || (keyboard && s.context.egui_wants_keyboard_input())
        })
    }

    /// Once per frame after the game's draw: builds the panel with `fill` (only while it is open).
    pub fn build(fill: impl FnOnce(&egui::Context)) {
        let Some((context, raw)) = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let s = &mut *s;
            s.built = None;
            let (true, Some(input), Some(window)) = (s.open, &mut s.input, &s.window) else { return None };
            Some((s.context.clone(), input.take_egui_input(window)))
        }) else {
            return;
        };
        context.begin_pass(raw);
        fill(&context);
        let output = context.end_pass();
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let s = &mut *s;
            if let (Some(input), Some(window)) = (&mut s.input, &s.window) {
                input.handle_platform_output(window, output.platform_output);
            }
            s.textures.append(output.textures_delta);
            s.built = Some((primitives, output.pixels_per_point));
        });
    }

    /// Draws what build made on the window's texture, over the game.
    pub fn render(device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, format: wgpu::TextureFormat, width: u32, height: u32) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let s = &mut *s;
            let Some((primitives, pixels_per_point)) = s.built.take() else { return };
            let gpu = s.gpu.get_or_insert_with(|| Gpu::new(device, format));
            let mut delta = std::mem::take(&mut s.textures);
            gpu.update_textures(device, queue, &delta);
            gpu.draw(device, queue, encoder, view, &primitives, pixels_per_point, width, height);
            for id in &delta.free {
                gpu.textures.remove(id);
            }
            delta.clear();
        });
    }

    pub fn stop() {
        attach(None, 0);
    }
}

const SHADER: &str = r#"
struct Locals { screen: vec2<f32>, srgb_target: u32, pad: u32 }
@group(0) @binding(0) var<uniform> locals: Locals;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> }

@vertex fn vs(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: u32) -> Out {
    var o: Out;
    o.position = vec4<f32>(2.0 * pos.x / locals.screen.x - 1.0, 1.0 - 2.0 * pos.y / locals.screen.y, 0.0, 1.0);
    o.uv = uv;
    o.color = vec4<f32>(f32(color & 255u), f32((color >> 8u) & 255u), f32((color >> 16u) & 255u), f32(color >> 24u)) / 255.0;
    return o;
}

fn linear_from_gamma(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c < vec3<f32>(0.04045));
}

// egui's colours and textures are sRGB-encoded and premultiplied; an sRGB target encodes them again.
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = in.color * textureSample(image, image_sampler, in.uv);
    if locals.srgb_target == 1u {
        return vec4<f32>(linear_from_gamma(c.rgb), c.a);
    }
    return c;
}
"#;

const VERTEX_SIZE: u64 = 20;

impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("debug panel"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let locals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("debug panel locals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("debug panel texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("debug panel"),
            bind_group_layouts: &[Some(&locals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let attributes = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 8, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint32, offset: 16, shader_location: 2 },
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("debug panel"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: VERTEX_SIZE, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let locals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("debug panel locals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let locals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("debug panel locals"),
            layout: &locals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: locals.as_entire_binding() }],
        });
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: filter, min_filter: filter, ..Default::default() })
        };
        Gpu {
            pipeline,
            format,
            locals,
            locals_bind,
            texture_layout,
            linear: sampler(wgpu::FilterMode::Linear),
            nearest: sampler(wgpu::FilterMode::Nearest),
            textures: HashMap::new(),
            vertices: None,
            indices: None,
        }
    }

    fn update_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, delta: &egui::TexturesDelta) {
        for (id, patches) in &delta.set {
            for patch in patches {
                let egui::ImageData::Color(image) = &patch.image;
                let [w, h] = image.resolution();
                let pixels: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                if patch.pos.is_none() {
                    let texture = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("debug panel"),
                        size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    });
                    let sampler = if patch.options.magnification == egui::TextureFilter::Nearest { &self.nearest } else { &self.linear };
                    let view = texture.create_view(&Default::default());
                    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("debug panel texture"),
                        layout: &self.texture_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                        ],
                    });
                    self.textures.insert(*id, (texture, bind));
                }
                let Some((texture, _)) = self.textures.get(id) else { continue };
                let [x, y] = patch.pos.unwrap_or([0, 0]);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x: x as u32, y: y as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                    &pixels,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32 * 4), rows_per_image: None },
                    wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
                );
            }
        }
    }

    fn buffer(device: &wgpu::Device, slot: &mut Option<(wgpu::Buffer, u64)>, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
        if slot.as_ref().is_none_or(|(_, capacity)| *capacity < size) {
            let capacity = size.next_power_of_two().max(4096);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("debug panel"),
                size: capacity,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *slot = Some((buffer, capacity));
        }
        slot.as_ref().map(|(b, _)| b.clone()).expect("made above")
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        primitives: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 {
            return;
        }
        // Every mesh into one vertex and one index buffer.
        let mut vertices: Vec<u8> = Vec::new();
        let mut indices: Vec<u8> = Vec::new();
        let mut draws = Vec::new();
        for clipped in primitives {
            let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive else { continue };
            if mesh.indices.is_empty() {
                continue;
            }
            let base = (vertices.len() as u64 / VERTEX_SIZE) as i32;
            for v in &mesh.vertices {
                for value in [v.pos.x, v.pos.y, v.uv.x, v.uv.y] {
                    vertices.extend_from_slice(&value.to_le_bytes());
                }
                vertices.extend_from_slice(&v.color.to_array());
            }
            let first = (indices.len() / 4) as u32;
            for i in &mesh.indices {
                indices.extend_from_slice(&i.to_le_bytes());
            }
            // The clip rectangle in pixels, inside the target.
            let r = clipped.clip_rect;
            let x0 = ((r.min.x * pixels_per_point).round().max(0.0) as u32).min(width);
            let y0 = ((r.min.y * pixels_per_point).round().max(0.0) as u32).min(height);
            let x1 = ((r.max.x * pixels_per_point).round().max(0.0) as u32).min(width);
            let y1 = ((r.max.y * pixels_per_point).round().max(0.0) as u32).min(height);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            draws.push((mesh.texture_id, [x0, y0, x1 - x0, y1 - y0], first..first + mesh.indices.len() as u32, base));
        }
        if draws.is_empty() {
            return;
        }
        let vertex_buffer = Self::buffer(device, &mut self.vertices, wgpu::BufferUsages::VERTEX, vertices.len() as u64);
        let index_buffer = Self::buffer(device, &mut self.indices, wgpu::BufferUsages::INDEX, indices.len() as u64);
        queue.write_buffer(&vertex_buffer, 0, &vertices);
        queue.write_buffer(&index_buffer, 0, &indices);
        let srgb = u32::from(self.format.remove_srgb_suffix() != self.format);
        let screen = [width as f32 / pixels_per_point, height as f32 / pixels_per_point];
        let mut locals = Vec::with_capacity(16);
        locals.extend_from_slice(&screen[0].to_le_bytes());
        locals.extend_from_slice(&screen[1].to_le_bytes());
        locals.extend_from_slice(&srgb.to_le_bytes());
        locals.extend_from_slice(&0u32.to_le_bytes());
        queue.write_buffer(&self.locals, 0, &locals);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("debug panel"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.locals_bind, &[]);
        pass.set_vertex_buffer(0, vertex_buffer.slice(..vertices.len() as u64));
        pass.set_index_buffer(index_buffer.slice(..indices.len() as u64), wgpu::IndexFormat::Uint32);
        for (texture, [x, y, w, h], range, base) in draws {
            let Some((_, bind)) = self.textures.get(&texture) else { continue };
            pass.set_bind_group(1, bind, &[]);
            pass.set_scissor_rect(x, y, w, h);
            pass.draw_indexed(range, base, 0..1);
        }
    }
}
