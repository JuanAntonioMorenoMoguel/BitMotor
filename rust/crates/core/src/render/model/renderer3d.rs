//! 3D on the GPU: the queued models into the HDR scene, after the Background layer and before the World one,
//! with a depth buffer of their own. Two pipelines (back faces culled, or both sides drawn): vertices with
//! position, normal, uv and colour; five textures (colour, normal, metal-rough, occlusion, emission: plain
//! ones when the material has none), sampled repeating; ambient + sun + up to 8 point lights per model.

use super::{lighting3d, Material, MeshData, ModelDraw, PointLight3D, STATE};
use crate::colors::Color;
use crate::math::{Mat4, Vec3};
use crate::render::lighting;
use crate::render::renderer::{to_linear, Renderer};
use crate::render::texture::{Filter, Texture};
use std::cell::RefCell;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OBJECT_SIZE: u64 = 224;
const LIGHT_SIZE: u64 = 368;
/// One draw's uniforms: the object's at 0, the light's at 256.
const SLOT: u64 = 768;

pub(crate) struct Gpu3D {
    pipeline: wgpu::RenderPipeline,
    double_sided: wgpu::RenderPipeline,
    layout_uniforms: wgpu::BindGroupLayout,
    layout_textures: wgpu::BindGroupLayout,
    repeat_nearest: wgpu::Sampler,
    repeat_linear: wgpu::Sampler,
    depth: Option<(wgpu::TextureView, u32, u32)>,
    uniforms: Option<(wgpu::Buffer, u64, wgpu::BindGroup)>,
    white: Texture,
    flat_normal: Texture,
}

thread_local! {
    static GPU: RefCell<Option<Gpu3D>> = const { RefCell::new(None) };
}

/// The renderer stopped: the pipelines go (each mesh frees its own buffers when it is dropped).
pub(crate) fn stop() {
    GPU.with(|g| *g.borrow_mut() = None);
}

fn uniform_entry(binding: u32, size: u64, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: wgpu::BufferSize::new(size),
        },
        count: None,
    }
}

impl Gpu3D {
    fn new(device: &wgpu::Device) -> Gpu3D {
        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let layout_uniforms = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("model uniforms"),
            entries: &[uniform_entry(0, OBJECT_SIZE, both), uniform_entry(1, LIGHT_SIZE, both)],
        });
        let mut entries = Vec::new();
        for k in 0..5u32 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: k * 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: k * 2 + 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            });
        }
        let layout_textures =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("model textures"), entries: &entries });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("model"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/model.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("model"),
            bind_group_layouts: &[Some(&layout_uniforms), Some(&layout_textures)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4];
        let make = |cull: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("model"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 48,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make(Some(wgpu::Face::Back));
        let double_sided = make(None);
        // Models repeat their textures (UVs past 1 tile them); smooth ones with anisotropy.
        let sampler = |smooth: bool| {
            let filter = if smooth { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: None,
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: if smooth { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
                anisotropy_clamp: if smooth { 8 } else { 1 },
                lod_max_clamp: if smooth { 1000.0 } else { 0.0 },
                ..Default::default()
            })
        };
        Gpu3D {
            pipeline,
            double_sided,
            layout_uniforms,
            layout_textures,
            repeat_nearest: sampler(false),
            repeat_linear: sampler(true),
            depth: None,
            uniforms: None,
            white: Texture::from_pixels(1, 1, vec![255, 255, 255, 255], Filter::Nearest),
            flat_normal: Texture::from_pixels(1, 1, vec![128, 128, 255, 255], Filter::Nearest),
        }
    }

    fn depth(&mut self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        if let Some((view, w, h)) = &self.depth {
            if *w == width && *h == height {
                return view.clone();
            }
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("3D depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        self.depth = Some((view.clone(), width, height));
        view
    }

    /// A uniform buffer that holds `draws` slots, and its bind group.
    fn uniforms(&mut self, device: &wgpu::Device, draws: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
        let needed = draws.max(1) * SLOT;
        if let Some((buffer, size, bind)) = &self.uniforms {
            if *size >= needed {
                return (buffer.clone(), bind.clone());
            }
        }
        let size = needed.next_power_of_two();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("model uniforms"),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let binding = |binding: u32, size: u64| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size: wgpu::BufferSize::new(size) }),
        };
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("model uniforms"),
            layout: &self.layout_uniforms,
            entries: &[binding(0, OBJECT_SIZE), binding(1, LIGHT_SIZE)],
        });
        self.uniforms = Some((buffer.clone(), size, bind.clone()));
        (buffer, bind)
    }
}

fn upload(device: &wgpu::Device, queue: &wgpu::Queue, mesh: &MeshData) -> bool {
    if mesh.gpu.borrow().is_some() {
        return true;
    }
    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return false;
    }
    let floats: Vec<f32> = mesh.vertices.iter().flat_map(|v| v.floats()).collect();
    let make = |bytes: &[u8], usage: wgpu::BufferUsages| {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh"),
            size: bytes.len() as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytes);
        buffer
    };
    let vertices = make(bytemuck::cast_slice(&floats), wgpu::BufferUsages::VERTEX);
    let indices = make(bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX);
    *mesh.gpu.borrow_mut() = Some((vertices, indices));
    true
}

/// The 3x3 part of the inverse transpose, for normals under non-uniform scale.
fn normal_matrix(world: &Mat4) -> Mat4 {
    let mut m = *world;
    m.m[12] = 0.0;
    m.m[13] = 0.0;
    m.m[14] = 0.0;
    let inverse = m.inverse();
    let mut t = Mat4::IDENTITY;
    for r in 0..4 {
        for c in 0..4 {
            t.m[c * 4 + r] = inverse.m[r * 4 + c];
        }
    }
    t
}

fn push_color(out: &mut Vec<f32>, c: Color) {
    out.extend_from_slice(&[c.r, c.g, c.b, c.a]);
}

/// Lit with metal/roughness and the maps, or the plain diffuse light.
fn physical(m: &Material) -> bool {
    m.metallic != 0.0 || m.roughness != 1.0 || m.normal_map.is_some() || m.metal_rough_map.is_some() || m.occlusion_map.is_some()
}

/// True when there is something to draw this frame (after the lines and points were queued as a model).
pub(crate) fn any() -> bool {
    super::queue_overlay();
    STATE.with(|s| !s.borrow().queue.is_empty())
}

/// Draws the queued models into `scene` (the HDR target, `width` x `height` pixels) in a pass of their own.
pub(crate) fn draw_models(r: &Renderer, encoder: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, width: u32, height: u32) {
    let (mut queue, lights, camera) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        (std::mem::take(&mut s.queue), std::mem::take(&mut s.lights), s.camera)
    });
    if queue.is_empty() {
        return;
    }
    GPU.with(|g| {
        let mut g = g.borrow_mut();
        let gpu = g.get_or_insert_with(|| Gpu3D::new(&r.device));
        draw(r, gpu, encoder, scene, width, height, &mut queue, lights, &camera);
    });
}

#[allow(clippy::too_many_arguments)]
fn draw(
    r: &Renderer,
    gpu: &mut Gpu3D,
    encoder: &mut wgpu::CommandEncoder,
    scene: &wgpu::TextureView,
    width: u32,
    height: u32,
    queue: &mut [ModelDraw],
    lights: Vec<PointLight3D>,
    camera: &super::Camera3D,
) {
    let view_projection = camera.view_projection();
    let linear = super::super::renderer::linear_color();

    // Opaque first, then the translucent ones from far to near.
    let translucent = |d: &ModelDraw| d.tint.a * d.look.tint.a < 0.999;
    let distance = |d: &ModelDraw| (Vec3::new(d.world.m[12], d.world.m[13], d.world.m[14]) - camera.position).length_squared();
    queue.sort_by(|a, b| {
        let (ta, tb) = (translucent(a), translucent(b));
        if ta != tb {
            return ta.cmp(&tb);
        }
        if ta {
            distance(b).partial_cmp(&distance(a)).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            std::cmp::Ordering::Equal
        }
    });

    // The camera's viewport, from logical pixels to the scene's.
    let mut viewport = None;
    let v = camera.viewport;
    if v.width > 0.0 && v.height > 0.0 {
        let size = crate::screen::size();
        let sx = if size.x > 0.0 { width as f32 / size.x } else { 1.0 };
        let sy = if size.y > 0.0 { height as f32 / size.y } else { 1.0 };
        let (w, h) = (width as f32, height as f32);
        let x0 = (v.x * sx).clamp(0.0, w);
        let y0 = (v.y * sy).clamp(0.0, h);
        let x1 = ((v.x + v.width) * sx).clamp(0.0, w);
        let y1 = ((v.y + v.height) * sy).clamp(0.0, h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        viewport = Some(([v.x * sx, v.y * sy, v.width * sx, v.height * sy], [x0 as u32, y0 as u32, x1.ceil() as u32 - x0 as u32, y1.ceil() as u32 - y0 as u32]));
    }

    // The uniforms of every draw, then one write.
    let sun = lighting3d::sun_direction();
    let sun_color = to_linear(lighting3d::sun_color());
    let mut ambient = to_linear(lighting3d::ambient());
    ambient.a = if lighting::stepped() { 1.0 } else { 0.0 };
    let mut lights_by_reach: Vec<&PointLight3D> = lights.iter().collect();
    let mut bytes: Vec<u8> = Vec::with_capacity(queue.len() * SLOT as usize);
    let mut drawn = Vec::new();
    for (k, d) in queue.iter().enumerate() {
        if !upload(&r.device, &r.queue, &d.geometry) {
            continue;
        }
        let mut object: Vec<f32> = Vec::with_capacity(64);
        object.extend_from_slice(&view_projection.m);
        object.extend_from_slice(&d.world.m);
        object.extend_from_slice(&normal_matrix(&d.world).m);
        push_color(&mut object, Color::new(d.tint.r * d.look.tint.r, d.tint.g * d.look.tint.g, d.tint.b * d.look.tint.b, d.tint.a * d.look.tint.a));
        object.extend_from_slice(&[if linear { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);

        // The 8 lights that reach this model most.
        let mesh = &d.geometry;
        let centre = d.world.transform_point((mesh.min + mesh.max) * 0.5);
        let reach = |l: &PointLight3D| l.position.distance(centre) - l.radius;
        let count = lights_by_reach.len().min(8);
        lights_by_reach.sort_by(|a, b| reach(a).partial_cmp(&reach(b)).unwrap_or(std::cmp::Ordering::Equal));
        let look = &d.look;
        let mut light: Vec<f32> = Vec::with_capacity(92);
        light.extend_from_slice(&[sun.x, sun.y, sun.z, 0.0]);
        push_color(&mut light, sun_color);
        push_color(&mut light, ambient);
        light.extend_from_slice(&[look.emission, if look.unlit { 1.0 } else { 0.0 }, if linear { 1.0 } else { 0.0 }, count as f32]);
        for i in 0..8 {
            match lights_by_reach.get(i).filter(|_| i < count) {
                Some(l) => light.extend_from_slice(&[l.position.x, l.position.y, l.position.z, l.radius]),
                None => light.extend_from_slice(&[0.0; 4]),
            }
        }
        for i in 0..8 {
            match lights_by_reach.get(i).filter(|_| i < count) {
                Some(l) => {
                    let c = to_linear(l.color);
                    light.extend_from_slice(&[c.r * l.intensity, c.g * l.intensity, c.b * l.intensity, 0.0]);
                }
                None => light.extend_from_slice(&[0.0; 4]),
            }
        }
        light.extend_from_slice(&[camera.position.x, camera.position.y, camera.position.z, look.alpha_cutoff]);
        light.extend_from_slice(&[look.metallic, look.roughness, if physical(look) { 1.0 } else { 0.0 }, 0.0]);
        light.extend_from_slice(&[
            if look.normal_map.is_some() { if look.normal_scale != 0.0 { look.normal_scale } else { 1e-6 } } else { 0.0 },
            if look.metal_rough_map.is_some() { 1.0 } else { 0.0 },
            if look.occlusion_map.is_some() { look.occlusion_strength.max(1e-6) } else { 0.0 },
            if look.emission_map.is_some() { 1.0 } else { 0.0 },
        ]);
        let base = bytes.len();
        bytes.resize(base + SLOT as usize, 0);
        bytes[base..base + OBJECT_SIZE as usize].copy_from_slice(bytemuck::cast_slice(&object));
        bytes[base + 256..base + 256 + LIGHT_SIZE as usize].copy_from_slice(bytemuck::cast_slice(&light));
        drawn.push(k);
    }
    if drawn.is_empty() {
        return;
    }
    let (buffer, uniform_bind) = gpu.uniforms(&r.device, drawn.len() as u64);
    r.queue.write_buffer(&buffer, 0, &bytes);

    // The five textures of each draw (plain ones where the material has none).
    let bind_textures = |look: &Material| -> wgpu::BindGroup {
        let pick = |t: &Texture, fallback: &Texture| -> (wgpu::TextureView, Filter) {
            match r.texture_view(t) {
                Some(view) => (view, t.filter()),
                None => (r.texture_view(fallback).expect("a plain texture"), Filter::Nearest),
            }
        };
        let images = [
            pick(&look.image, &gpu.white),
            pick(&look.normal_map, &gpu.flat_normal),
            pick(&look.metal_rough_map, &gpu.white),
            pick(&look.occlusion_map, &gpu.white),
            pick(&look.emission_map, &gpu.white),
        ];
        let mut entries = Vec::new();
        for (k, (view, filter)) in images.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry { binding: k as u32 * 2, resource: wgpu::BindingResource::TextureView(view) });
            let sampler = if *filter == Filter::Linear { &gpu.repeat_linear } else { &gpu.repeat_nearest };
            entries.push(wgpu::BindGroupEntry { binding: k as u32 * 2 + 1, resource: wgpu::BindingResource::Sampler(sampler) });
        }
        r.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("model textures"), layout: &gpu.layout_textures, entries: &entries })
    };
    let texture_binds: Vec<wgpu::BindGroup> = drawn.iter().map(|&k| bind_textures(&queue[k].look)).collect();

    let depth = gpu.depth(&r.device, width, height);
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("3D"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: scene,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some((v, s)) = viewport {
        pass.set_viewport(v[0], v[1], v[2], v[3], 0.0, 1.0);
        pass.set_scissor_rect(s[0], s[1], s[2], s[3]);
    }
    let mut double = None;
    for (slot, &k) in drawn.iter().enumerate() {
        let d = &queue[k];
        let gpu_mesh = d.geometry.gpu.borrow();
        let Some((vertices, indices)) = gpu_mesh.as_ref() else { continue };
        if double != Some(d.look.double_sided) {
            pass.set_pipeline(if d.look.double_sided { &gpu.double_sided } else { &gpu.pipeline });
            double = Some(d.look.double_sided);
        }
        let offset = (slot as u64 * SLOT) as u32;
        pass.set_bind_group(0, &uniform_bind, &[offset, offset + 256]);
        pass.set_bind_group(1, &texture_binds[slot], &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..d.geometry.indices.len() as u32, 0, 0..1);
    }
}
