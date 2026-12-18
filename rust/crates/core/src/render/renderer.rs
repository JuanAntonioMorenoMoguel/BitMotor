//! The frame on the GPU (wgpu), in passes, all at the logical resolution:
//!   1. World sprites -> G-buffer (colour, normal + emission).
//!   2. Scene (HDR): clear colour, Background, the World lit (or plain), Glow (added), Overlay.
//!   3. Bloom (only when it is on): bright parts at half size, blurred across and down.
//!   4. Screen target: the scene + bloom with the screen effects and the flash, then the Hud, then fades.
//! The screen target is then scaled into the window with black bars, and optionally saved to a file.

use super::light::{self, lighting, LightInstance, ToneMap};
use super::sprite::{self, Layer, SpriteBatch, SpriteInstance, ALL_LAYERS};
use super::texture::{Filter, Image, Texture, TextureData};
use crate::colors::{self, Color};
use crate::math::{Rect, Vec2};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const RGBA8: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Uniform slots of 256 bytes (the dynamic offset alignment) per frame.
const PARAM_SLOT: u64 = 256;
const PARAM_SLOTS: u64 = 1024;

/// The GPU side of a Texture.
pub(crate) struct GpuImage {
    #[allow(dead_code)] // kept alive with its view; RenderTextures copy from it later
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    /// Its bind group for sprites, with the normal map it was made with (the normals' key).
    pub bind: Option<(usize, wgpu::BindGroup)>,
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

struct Pipelines {
    fill: wgpu::RenderPipeline,
    hud: wgpu::RenderPipeline,
    hud_glow: wgpu::RenderPipeline,
    world: wgpu::RenderPipeline,
    scene: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    bloom_extract: wgpu::RenderPipeline,
    bloom_blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    texture: wgpu::RenderPipeline,
    texture_glow: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
}

/// A growing GPU buffer the shaders read.
struct Storage {
    buffer: wgpu::Buffer,
    capacity: u64,
}

pub(crate) struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    linear: bool,
    screen_format: wgpu::TextureFormat,
    albedo_format: wgpu::TextureFormat,
    layout_data: wgpu::BindGroupLayout,
    layout_images: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    nearest: wgpu::Sampler,
    smooth: wgpu::Sampler,
    flat_normals: Texture,
    sprites: Storage,
    lights: Storage,
    params: wgpu::Buffer,
    params_data: RefCell<Vec<u8>>,
    sprite_bind: Option<wgpu::BindGroup>,
    light_bind: Option<wgpu::BindGroup>,
    screen: Option<Target>,
    albedo: Option<Target>,
    normal: Option<Target>,
    scene: Option<Target>,
    bloom_a: Option<Target>,
    bloom_b: Option<Target>,
    slide: Option<Target>,
    instances: Vec<SpriteInstance>,
    batches: Vec<SpriteBatch>,
    vsync: bool,
}

struct Fill {
    tint: Color,
    area: Option<Rect>,
}

struct FrameRequests {
    clear: Color,
    fills: Vec<Fill>,
    screenshot: Option<PathBuf>,
}

thread_local! {
    static RENDERER: RefCell<Option<Renderer>> = const { RefCell::new(None) };
    static FRAME: RefCell<FrameRequests> = const { RefCell::new(FrameRequests { clear: colors::BLACK, fills: Vec::new(), screenshot: None }) };
    static LINEAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Config::linear_color.
pub fn linear_color() -> bool {
    LINEAR.with(|l| l.get())
}

/// A colour as the shaders want it (sRGB to linear with linear colour; unchanged otherwise).
pub fn to_linear(color: Color) -> Color {
    if linear_color() { color.to_linear() } else { color }
}

/// None when there is no renderer, or while it is busy drawing (a CustomRenderer calling back in).
pub(crate) fn with_renderer<R>(f: impl FnOnce(&mut Renderer) -> R) -> Option<R> {
    RENDERER.with(|r| r.try_borrow_mut().ok().and_then(|mut r| r.as_mut().map(f)))
}

pub(crate) fn has_renderer() -> bool {
    RENDERER.with(|r| r.try_borrow().map_or(true, |r| r.is_some()))
}

fn blend(kind: &str) -> Option<wgpu::BlendState> {
    use wgpu::{BlendComponent, BlendFactor as F, BlendOperation as Op};
    let alpha = BlendComponent { src_factor: F::One, dst_factor: F::OneMinusSrcAlpha, operation: Op::Add };
    match kind {
        // Straight alpha over what is already there.
        "alpha" => Some(wgpu::BlendState {
            color: BlendComponent { src_factor: F::SrcAlpha, dst_factor: F::OneMinusSrcAlpha, operation: Op::Add },
            alpha,
        }),
        // The colour already multiplied by its alpha (G-buffer and the light pass).
        "premultiplied" => Some(wgpu::BlendState { color: alpha, alpha }),
        // Adds light: the colour times its alpha, the target's alpha unchanged.
        "add" => Some(wgpu::BlendState {
            color: BlendComponent { src_factor: F::SrcAlpha, dst_factor: F::One, operation: Op::Add },
            alpha: BlendComponent { src_factor: F::Zero, dst_factor: F::One, operation: Op::Add },
        }),
        _ => None,
    }
}

impl Renderer {
    /// Creates the GPU device for the window. None (logged) if there is no usable GPU.
    pub fn new(window: Arc<winit::window::Window>, vsync: bool, linear: bool) -> Option<Renderer> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                crate::error!("Cannot draw in the window: {e}");
                return None;
            }
        };
        let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })) {
            Ok(a) => a,
            Err(e) => {
                crate::error!("No usable GPU: {e}");
                return None;
            }
        };
        let info = adapter.get_info();
        crate::info!("GPU: {} ({:?})", info.name, info.backend);
        // 32-bit float targets can be sampled with filtering where the GPU allows it (CustomRenderer data).
        let features = adapter.features() & wgpu::Features::FLOAT32_FILTERABLE;
        let (device, queue) = match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: features,
            ..Default::default()
        })) {
            Ok(d) => d,
            Err(e) => {
                crate::error!("Cannot open the GPU: {e}");
                return None;
            }
        };
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| (f.remove_srgb_suffix() != *f) == linear)
            .unwrap_or(caps.formats[0]);
        let present_mode = present_mode(&caps, vsync);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: Default::default(),
        };
        surface.configure(&device, &config);
        LINEAR.with(|l| l.set(linear));
        let screen_format = if linear { wgpu::TextureFormat::Rgba8UnormSrgb } else { RGBA8 };
        let albedo_format = if linear { HDR } else { RGBA8 };

        let layout_data = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("data"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                },
            ],
        });
        let image_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout_images = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("images"),
            entries: &[image_entry(0), sampler_entry(1), image_entry(2), sampler_entry(3)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout_data), Some(&layout_images)],
            immediate_size: 0,
        });
        let sprite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sprite.wgsl").into()),
        });
        let screen_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("screen"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/screen.wgsl").into()),
        });
        let make = |shader: &wgpu::ShaderModule, fragment: &str, targets: &[(wgpu::TextureFormat, &str)]| {
            let targets: Vec<Option<wgpu::ColorTargetState>> = targets
                .iter()
                .map(|(format, kind)| {
                    Some(wgpu::ColorTargetState { format: *format, blend: blend(kind), write_mask: wgpu::ColorWrites::ALL })
                })
                .collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = Pipelines {
            fill: make(&screen_shader, "fill", &[(screen_format, "alpha")]),
            hud: make(&sprite_shader, "fs", &[(screen_format, "alpha")]),
            hud_glow: make(&sprite_shader, "fs", &[(screen_format, "add")]),
            world: make(&sprite_shader, "fs_world", &[(albedo_format, "premultiplied"), (RGBA8, "premultiplied")]),
            scene: make(&sprite_shader, "fs", &[(HDR, "alpha")]),
            glow: make(&sprite_shader, "fs", &[(HDR, "add")]),
            light: make(&screen_shader, "light", &[(HDR, "premultiplied")]),
            bloom_extract: make(&screen_shader, "bloom_extract", &[(HDR, "none")]),
            bloom_blur: make(&screen_shader, "bloom_blur", &[(HDR, "none")]),
            composite: make(&screen_shader, "composite", &[(screen_format, "none")]),
            texture: make(&sprite_shader, "fs", &[(RGBA8, "alpha")]),
            texture_glow: make(&sprite_shader, "fs", &[(RGBA8, "add")]),
            blit: make(&screen_shader, "blit", &[(format, "none")]),
        };
        let sampler = |filter: wgpu::FilterMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                // Sprites only read the first level; mipmaps are for 3D models.
                lod_max_clamp: 0.0,
                ..Default::default()
            })
        };
        let nearest = sampler(wgpu::FilterMode::Nearest);
        let smooth = sampler(wgpu::FilterMode::Linear);
        let storage = |label: &str| Storage {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 64 * 1024,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            capacity: 64 * 1024,
        };
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: PARAM_SLOT * PARAM_SLOTS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (sprites, lights) = (storage("sprites"), storage("lights"));
        let flat_normals = Texture::from_pixels(1, 1, vec![128, 128, 255, 0], Filter::Nearest);
        Some(Renderer {
            device,
            queue,
            surface,
            config,
            linear,
            screen_format,
            albedo_format,
            layout_data,
            layout_images,
            pipelines,
            nearest,
            smooth,
            flat_normals,
            sprites,
            lights,
            params,
            params_data: RefCell::new(Vec::new()),
            sprite_bind: None,
            light_bind: None,
            screen: None,
            albedo: None,
            normal: None,
            scene: None,
            bloom_a: None,
            bloom_b: None,
            slide: None,
            instances: Vec::new(),
            batches: Vec::new(),
            vsync,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        if self.vsync == vsync {
            return;
        }
        self.vsync = vsync;
        // The capabilities were checked at start: Fifo is always there; the others fall back to it.
        self.config.present_mode = if vsync { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoNoVsync };
        self.surface.configure(&self.device, &self.config);
    }

    fn sampler(&self, filter: Filter) -> &wgpu::Sampler {
        match filter {
            Filter::Nearest => &self.nearest,
            Filter::Linear => &self.smooth,
        }
    }

    /// The texture on the GPU, uploading it first if needed.
    fn upload(&self, data: &TextureData) {
        if data.gpu.borrow().is_some() {
            return;
        }
        // Smooth textures get their mipmaps (only 3D models sample past the first level).
        let levels = if data.filter == Filter::Linear && !data.target { 32 - data.width.max(data.height).leading_zeros() } else { 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: data.width, height: data.height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: RGBA8,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | if data.target { wgpu::TextureUsages::RENDER_ATTACHMENT } else { wgpu::TextureUsages::empty() },
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        if !data.target {
            let pixels = data.pixels.borrow();
            let (mut level, mut width, mut height) = (pixels.clone(), data.width, data.height);
            for mip in 0..levels {
                if mip > 0 {
                    (level, width, height) = super::texture::half_size(&level, width, height);
                }
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: mip, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &level,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
                    wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                );
            }
        }
        let view = texture.create_view(&Default::default());
        *data.gpu.borrow_mut() = Some(GpuImage { texture, view, bind: None });
    }

    /// The bind group of a sprite batch: its texture and normal map (flat if it has none).
    fn image_bind(&self, source: &Texture) -> Option<wgpu::BindGroup> {
        let data = source.0.as_ref()?;
        self.upload(data);
        let normals = data.normals.borrow().clone();
        let normals = if normals.is_some() { normals } else { self.flat_normals.clone() };
        let key = normals.key();
        if let Some((k, bind)) = data.gpu.borrow().as_ref().and_then(|g| g.bind.as_ref()) {
            if *k == key {
                return Some(bind.clone());
            }
        }
        let normal_data = normals.0.as_ref()?;
        self.upload(normal_data);
        let gpu = data.gpu.borrow();
        let normal_gpu = normal_data.gpu.borrow();
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout_images,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&gpu.as_ref()?.view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(self.sampler(data.filter)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&normal_gpu.as_ref()?.view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(self.sampler(normals.filter())) },
            ],
        });
        drop(gpu);
        drop(normal_gpu);
        if let Some(g) = data.gpu.borrow_mut().as_mut() {
            g.bind = Some((key, bind.clone()));
        }
        Some(bind)
    }

    /// Two views and samplers for a full-screen pass.
    fn pair(&self, a: &wgpu::TextureView, a_filter: Filter, b: &wgpu::TextureView, b_filter: Filter) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout_images,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(self.sampler(a_filter)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(self.sampler(b_filter)) },
            ],
        })
    }

    fn data_bind(&self, storage: &Storage) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout_data,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: storage.buffer.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 0,
                        size: wgpu::BufferSize::new(64),
                    }),
                },
            ],
        })
    }

    /// Adds 16 floats of parameters for this frame; returns their dynamic offset.
    fn param(&self, values: [f32; 16]) -> u32 {
        let mut data = self.params_data.borrow_mut();
        let offset = data.len() as u64;
        if offset + PARAM_SLOT > PARAM_SLOT * PARAM_SLOTS {
            crate::error!("renderer: too many passes in one frame");
            return 0;
        }
        data.extend_from_slice(bytemuck::cast_slice(&values));
        data.resize((offset + PARAM_SLOT) as usize, 0);
        offset as u32
    }

    fn fill_storage(device: &wgpu::Device, queue: &wgpu::Queue, storage: &mut Storage, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        if bytes.len() as u64 > storage.capacity {
            let mut capacity = storage.capacity.max(64 * 1024);
            while capacity < bytes.len() as u64 {
                capacity *= 2;
            }
            storage.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: capacity,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            storage.capacity = capacity;
            queue.write_buffer(&storage.buffer, 0, bytes);
            return true; // its bind group must be made again
        }
        queue.write_buffer(&storage.buffer, 0, bytes);
        false
    }

    fn prepare(&self, target: &mut Option<Target>, format: wgpu::TextureFormat, width: u32, height: u32, copy: bool) {
        if target.as_ref().is_some_and(|t| t.width == width && t.height == height && t.texture.format() == format) {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | if copy { wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST } else { wgpu::TextureUsages::empty() },
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        *target = Some(Target { texture, view, width, height });
    }

    /// The targets follow screen::size.
    fn prepare_targets(&mut self) -> Option<(u32, u32)> {
        let custom = super::gpu::has_custom_renderer();
        let size = if custom { crate::screen::pixel_size() } else { crate::screen::size() };
        let (width, height) = (size.x.round() as u32, size.y.round() as u32);
        if width == 0 || height == 0 {
            return None;
        }
        if custom {
            // Only the screen: the CustomRenderer makes its own targets.
            let mut screen = self.screen.take();
            self.prepare(&mut screen, self.screen_format, width, height, true);
            self.screen = screen;
            return Some((width, height));
        }
        let (hw, hh) = ((width / 2).max(1), (height / 2).max(1));
        let mut t = [self.screen.take(), self.albedo.take(), self.normal.take(), self.scene.take(), self.bloom_a.take(), self.bloom_b.take()];
        self.prepare(&mut t[0], self.screen_format, width, height, true);
        self.prepare(&mut t[1], self.albedo_format, width, height, false);
        self.prepare(&mut t[2], RGBA8, width, height, false);
        self.prepare(&mut t[3], HDR, width, height, false);
        self.prepare(&mut t[4], HDR, hw, hh, false);
        self.prepare(&mut t[5], HDR, hw, hh, false);
        let [a, b, c, d, e, f] = t;
        (self.screen, self.albedo, self.normal, self.scene, self.bloom_a, self.bloom_b) = (a, b, c, d, e, f);
        Some((width, height))
    }

    fn draw_batches(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        glow: Option<&wgpu::RenderPipeline>,
        layers: &[Layer],
        batches: &[SpriteBatch],
        offset: u32,
    ) {
        let Some(data) = &self.sprite_bind else { return };
        pass.set_bind_group(0, data, &[offset]);
        let mut bound: Option<*const wgpu::RenderPipeline> = None;
        for batch in batches {
            if !layers.contains(&batch.layer) {
                continue;
            }
            let Some(images) = self.image_bind(&batch.source) else { continue };
            let use_pipeline = if batch.layer == Layer::Glow { glow.unwrap_or(pipeline) } else { pipeline };
            if bound != Some(use_pipeline as *const _) {
                pass.set_pipeline(use_pipeline);
                bound = Some(use_pipeline as *const _);
            }
            pass.set_bind_group(1, &images, &[]);
            pass.draw(0..6, batch.first..batch.first + batch.count);
        }
    }

    /// Renders and presents this frame.
    pub fn end_frame(&mut self) {
        let Some((width, height)) = self.prepare_targets() else { return };
        self.params_data.borrow_mut().clear();
        let (clear, fills, screenshot) =
            FRAME.with(|f| {
                let mut f = f.borrow_mut();
                (f.clear, std::mem::take(&mut f.fills), f.screenshot.take())
            });

        // Sprites and lights to the GPU: the screen's, then each RenderTexture's.
        let (queue, mut targets) = sprite::STATE.with(|s| {
            let mut s = s.borrow_mut();
            (std::mem::take(&mut s.queue), std::mem::take(&mut s.targets))
        });
        let mut instances = std::mem::take(&mut self.instances);
        let mut batches = std::mem::take(&mut self.batches);
        sprite::build_sprites(&queue, &mut instances, &mut batches);
        let mut more = Vec::new();
        for target in &mut targets {
            sprite::build_sprites(&target.queue, &mut more, &mut target.batches);
            for b in &mut target.batches {
                b.first += instances.len() as u32;
            }
            instances.extend_from_slice(&more);
        }
        let mut lights: Vec<LightInstance> = light::STATE.with(|s| std::mem::take(&mut s.borrow_mut().lights));
        if self.linear {
            for l in &mut lights {
                let c = Color::new(l.r, l.g, l.b, 1.0).to_linear();
                (l.r, l.g, l.b) = (c.r, c.g, c.b);
            }
        }
        if Self::fill_storage(&self.device, &self.queue, &mut self.sprites, bytemuck::cast_slice(&instances)) || self.sprite_bind.is_none() {
            self.sprite_bind = Some(self.data_bind(&self.sprites));
        }
        if Self::fill_storage(&self.device, &self.queue, &mut self.lights, bytemuck::cast_slice(&lights)) || self.light_bind.is_none() {
            self.light_bind = Some(self.data_bind(&self.lights));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());

        // The RenderTextures, before the screen uses them.
        for target in &targets {
            let Some(data) = target.target.0.as_ref() else { continue };
            self.upload(data);
            let offset = self.param([data.width as f32, data.height as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            let gpu = data.gpu.borrow();
            let Some(gpu) = gpu.as_ref() else { continue };
            let c = target.clear_color;
            let load = if target.clear {
                wgpu::LoadOp::Clear(wgpu::Color { r: c.r as f64, g: c.g as f64, b: c.b as f64, a: c.a as f64 })
            } else {
                wgpu::LoadOp::Load
            };
            let mut pass = begin_pass(&mut encoder, &[&gpu.view], load);
            self.draw_batches(&mut pass, &self.pipelines.texture, Some(&self.pipelines.texture_glow), &ALL_LAYERS, &target.batches, offset);
        }

        let logical = crate::screen::size();
        let linear = if self.linear { 1.0 } else { 0.0 };
        let sprite_offset = self.param([logical.x, logical.y, linear, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        if super::gpu::has_custom_renderer() {
            self.end_custom_frame(encoder, &batches, sprite_offset, &fills, screenshot, width, height);
            instances.clear();
            batches.clear();
            self.instances = instances;
            self.batches = batches;
            return;
        }
        let has = |layer: Layer| batches.iter().any(|b| b.layer == layer);
        let (screen, albedo, normal, scene, bloom_a, bloom_b) = (
            self.screen.as_ref().unwrap(),
            self.albedo.as_ref().unwrap(),
            self.normal.as_ref().unwrap(),
            self.scene.as_ref().unwrap(),
            self.bloom_a.as_ref().unwrap(),
            self.bloom_b.as_ref().unwrap(),
        );

        // 1. The World into the G-buffer.
        let world = has(Layer::World);
        if world {
            let mut pass = begin_pass(&mut encoder, &[&albedo.view, &normal.view], wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            self.draw_batches(&mut pass, &self.pipelines.world, None, &[Layer::World], &batches, sprite_offset);
        }
        // 2. The scene: background, the lit world, glow and overlay.
        let ambient = to_linear(lighting::ambient());
        let lit = lighting::enabled();
        let count = if lit { lights.len() as f32 } else { 0.0 };
        let light_offset = self.param([ambient.r, ambient.g, ambient.b, count, if lit { 1.0 } else { 0.0 }, if lighting::stepped() { 1.0 } else { 0.0 }, linear, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let gbuffer = self.pair(&albedo.view, Filter::Nearest, &normal.view, Filter::Nearest);
        {
            let c = to_linear(clear);
            let mut pass = begin_pass(&mut encoder, &[&scene.view], wgpu::LoadOp::Clear(wgpu::Color { r: c.r as f64, g: c.g as f64, b: c.b as f64, a: c.a as f64 }));
            self.draw_batches(&mut pass, &self.pipelines.scene, None, &[Layer::Background], &batches, sprite_offset);
        }
        // 2b. The 3D models, between the background and the lit world, with a depth buffer of their own.
        #[cfg(feature = "3d")]
        if super::model::renderer3d::any() {
            super::model::renderer3d::draw_models(self, &mut encoder, &scene.view, width, height);
        }
        {
            let mut pass = begin_pass(&mut encoder, &[&scene.view], wgpu::LoadOp::Load);
            if world {
                pass.set_pipeline(&self.pipelines.light);
                pass.set_bind_group(0, self.light_bind.as_ref().unwrap(), &[light_offset]);
                pass.set_bind_group(1, &gbuffer, &[]);
                pass.draw(0..3, 0..1);
            }
            self.draw_batches(&mut pass, &self.pipelines.scene, Some(&self.pipelines.glow), &[Layer::Glow, Layer::Overlay], &batches, sprite_offset);
        }
        // 3. Bloom.
        let bloom = lighting::bloom();
        if bloom > 0.0 {
            let o = self.param([lighting::bloom_threshold(), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            let across = self.param([1.0 / bloom_a.width as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            let down = self.param([0.0, 1.0 / bloom_a.height as f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            let steps = [
                (&scene.view, &bloom_a.view, &self.pipelines.bloom_extract, o),
                (&bloom_a.view, &bloom_b.view, &self.pipelines.bloom_blur, across),
                (&bloom_b.view, &bloom_a.view, &self.pipelines.bloom_blur, down),
            ];
            for (source, into, pipeline, offset) in steps {
                let images = self.pair(source, Filter::Linear, source, Filter::Linear);
                let mut pass = begin_pass(&mut encoder, &[into], wgpu::LoadOp::Clear(wgpu::Color::BLACK));
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, self.light_bind.as_ref().unwrap(), &[offset]);
                pass.set_bind_group(1, &images, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        // 4. The screen: composite with the effects and the flash, the Hud, the fades.
        let effects = light::effects();
        let flash = to_linear(light::flash_color());
        let composite = self.param([
            bloom,
            if lit { 1.0 } else { 0.0 },
            crate::time::total() as f32,
            linear,
            effects.vignette,
            effects.grain,
            effects.aberration,
            effects.saturation,
            flash.r,
            flash.g,
            flash.b,
            light::flash_amount(),
            width as f32,
            height as f32,
            lighting::exposure(),
            if lighting::tone() == ToneMap::Filmic { 1.0 } else { 0.0 },
        ]);
        let fill_offsets: Vec<(u32, Option<Rect>)> = fills
            .iter()
            .map(|f| {
                let c = to_linear(f.tint);
                (self.param([c.r, c.g, c.b, c.a, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), f.area)
            })
            .collect();
        let scene_bloom = self.pair(&scene.view, Filter::Nearest, &bloom_a.view, Filter::Linear);
        {
            let mut pass = begin_pass(&mut encoder, &[&screen.view], wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(&self.pipelines.composite);
            pass.set_bind_group(0, self.light_bind.as_ref().unwrap(), &[composite]);
            pass.set_bind_group(1, &scene_bloom, &[]);
            pass.draw(0..3, 0..1);
            self.draw_batches(&mut pass, &self.pipelines.hud, Some(&self.pipelines.hud_glow), &[Layer::Hud], &batches, sprite_offset);
            self.draw_fills(&mut pass, &fill_offsets, &scene_bloom, width, height, logical);
        }
        self.finish(encoder, screenshot, width, height);
        instances.clear();
        batches.clear();
        self.instances = instances;
        self.batches = batches;
    }

    fn fill_offsets(&self, fills: &[Fill]) -> Vec<(u32, Option<Rect>)> {
        fills
            .iter()
            .map(|f| {
                let c = to_linear(f.tint);
                (self.param([c.r, c.g, c.b, c.a, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), f.area)
            })
            .collect()
    }

    /// The fades and fills, over the screen (scissored to their areas).
    fn draw_fills(&self, pass: &mut wgpu::RenderPass<'_>, fills: &[(u32, Option<Rect>)], images: &wgpu::BindGroup, width: u32, height: u32, logical: Vec2) {
        if fills.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipelines.fill);
        pass.set_bind_group(1, images, &[]);
        let (sx, sy) = (width as f32 / logical.x.max(1.0), height as f32 / logical.y.max(1.0));
        for (offset, area) in fills {
            let (mut x, mut y, mut w, mut h) = (0, 0, width, height);
            if let Some(a) = area {
                let left = (a.x * sx).round().clamp(0.0, width as f32) as u32;
                let top = (a.y * sy).round().clamp(0.0, height as f32) as u32;
                let right = (a.right() * sx).round().clamp(0.0, width as f32) as u32;
                let bottom = (a.bottom() * sy).round().clamp(0.0, height as f32) as u32;
                if right <= left || bottom <= top {
                    continue;
                }
                (x, y, w, h) = (left, top, right - left, bottom - top);
            }
            pass.set_scissor_rect(x, y, w, h);
            pass.set_bind_group(0, self.light_bind.as_ref().unwrap(), &[*offset]);
            pass.draw(0..3, 0..1);
        }
        pass.set_scissor_rect(0, 0, width, height);
    }

    /// A CustomRenderer's frame into the screen target, then the fades on top.
    #[allow(clippy::too_many_arguments)]
    fn end_custom_frame(&mut self, mut encoder: wgpu::CommandEncoder, batches: &[SpriteBatch], sprite_offset: u32, fills: &[Fill], screenshot: Option<PathBuf>, width: u32, height: u32) {
        let fill_offsets = self.fill_offsets(fills);
        {
            let screen = self.screen.as_ref().unwrap();
            super::gpu::render_custom(self, &mut encoder, (&screen.texture, &screen.view), batches, sprite_offset);
        }
        if !fill_offsets.is_empty() {
            let images = self.image_bind(&self.flat_normals.clone());
            if let Some(images) = images {
                let screen = self.screen.as_ref().unwrap();
                let mut pass = begin_pass(&mut encoder, &[&screen.view], wgpu::LoadOp::Load);
                self.draw_fills(&mut pass, &fill_offsets, &images, width, height, crate::screen::size());
            }
        }
        self.finish(encoder, screenshot, width, height);
    }

    /// Screenshot, slide snapshot, present and submit.
    fn finish(&mut self, mut encoder: wgpu::CommandEncoder, screenshot: Option<PathBuf>, width: u32, height: u32) {
        let download = screenshot.map(|path| (path, self.start_download(&mut encoder, width, height)));
        if crate::scenes::detail::snapshot_wanted() {
            let mut slide = self.slide.take();
            self.prepare(&mut slide, self.screen_format, width, height, true);
            if let (Some(slide), Some(screen)) = (&slide, &self.screen) {
                encoder.copy_texture_to_texture(screen.texture.as_image_copy(), slide.texture.as_image_copy(), screen.texture.size());
            }
            self.slide = slide;
        }
        // Into the window.
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                None
            }
            _ => None,
        };
        if let Some(frame) = &frame {
            let view = frame.texture.create_view(&Default::default());
            self.present(&mut encoder, &view, width, height);
            #[cfg(feature = "debug")]
            super::debug_panel::detail::render(&self.device, &self.queue, &mut encoder, &view, self.config.format, self.config.width, self.config.height);
        }
        self.queue.write_buffer(&self.params, 0, &self.params_data.borrow());
        super::gpu::finish_frame();
        self.queue.submit([encoder.finish()]);
        if let Some(frame) = frame {
            self.queue.present(frame);
        }
        if let Some((path, buffer)) = download {
            self.finish_download(buffer, width, height, &path);
        }
    }

    /// Frame::draw_2d: this frame's sprites into a CustomRenderer's pass, unlit.
    pub(crate) fn draw_sprites_2d(&self, pass: &mut wgpu::RenderPass<'_>, hdr: bool, layers: &[Layer], batches: &[SpriteBatch], offset: u32) {
        if hdr {
            self.draw_batches(pass, &self.pipelines.scene, Some(&self.pipelines.glow), layers, batches, offset);
        } else {
            self.draw_batches(pass, &self.pipelines.hud, Some(&self.pipelines.hud_glow), layers, batches, offset);
        }
    }

    /// The view of a texture on the GPU (uploading it first), for Frame::bind_texture.
    pub(crate) fn texture_view(&self, texture: &Texture) -> Option<wgpu::TextureView> {
        let data = texture.0.as_ref()?;
        self.upload(data);
        data.gpu.borrow().as_ref().map(|g| g.view.clone())
    }

    /// Scales the screen target into the window, black around it. During a slide the new frame and the held
    /// old one go side by side.
    fn present(&mut self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, width: u32, height: u32) {
        let window = Vec2::new(self.config.width as f32, self.config.height as f32);
        let area = crate::screen::viewport_for(window);
        let slide = crate::scenes::detail::slide().filter(|_| self.slide.as_ref().is_some_and(|s| s.width == width && s.height == height));
        // (source, uv rect, viewport rect)
        let mut parts: Vec<(bool, [f32; 4], Rect)> = Vec::new();
        match slide {
            None => parts.push((false, [0.0, 0.0, 1.0, 1.0], area)),
            Some((progress, towards)) => {
                use crate::scenes::Side;
                let across = matches!(towards, Side::Left | Side::Right);
                let room = if across { area.width } else { area.height };
                let gone = room * progress;
                let part = |from: f32, size: f32, at: f32, length: f32| -> ([f32; 4], Rect) {
                    if across {
                        ([from, 0.0, size, 1.0], Rect::new(area.x + at, area.y, length, area.height))
                    } else {
                        ([0.0, from, 1.0, size], Rect::new(area.x, area.y + at, area.width, length))
                    }
                };
                if matches!(towards, Side::Left | Side::Up) {
                    let (uv, r) = part(progress, 1.0 - progress, 0.0, room - gone);
                    parts.push((true, uv, r));
                    let (uv, r) = part(0.0, progress, room - gone, gone);
                    parts.push((false, uv, r));
                } else {
                    let (uv, r) = part(0.0, 1.0 - progress, gone, room - gone);
                    parts.push((true, uv, r));
                    let (uv, r) = part(1.0 - progress, progress, 0.0, gone);
                    parts.push((false, uv, r));
                }
            }
        }
        let draws: Vec<(wgpu::BindGroup, u32, Rect)> = parts
            .into_iter()
            .filter(|(_, _, r)| r.width >= 1.0 && r.height >= 1.0)
            .map(|(old, uv, r)| {
                let source = if old { &self.slide.as_ref().unwrap().view } else { &self.screen.as_ref().unwrap().view };
                let images = self.pair(source, Filter::Nearest, source, Filter::Nearest);
                let offset = self.param([uv[0], uv[1], uv[2], uv[3], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                (images, offset, r)
            })
            .collect();
        let mut pass = begin_pass(encoder, &[view], wgpu::LoadOp::Clear(wgpu::Color::BLACK));
        pass.set_pipeline(&self.pipelines.blit);
        for (images, offset, r) in &draws {
            let x = r.x.max(0.0);
            let y = r.y.max(0.0);
            let w = r.width.min(window.x - x);
            let h = r.height.min(window.y - y);
            if w < 1.0 || h < 1.0 {
                continue;
            }
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_bind_group(0, self.light_bind.as_ref().unwrap(), &[*offset]);
            pass.set_bind_group(1, images, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn start_download(&self, encoder: &mut wgpu::CommandEncoder, width: u32, height: u32) -> wgpu::Buffer {
        let row = (width * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size: (row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let screen = self.screen.as_ref().unwrap();
        encoder.copy_texture_to_buffer(
            screen.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        buffer
    }

    fn finish_download(&self, buffer: wgpu::Buffer, width: u32, height: u32, path: &std::path::Path) {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        if self.device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
            crate::error!("Screenshot: the GPU did not finish the frame");
            return;
        }
        let row = (width * 4).div_ceil(256) * 256;
        let Ok(mapped) = slice.get_mapped_range() else {
            crate::error!("Screenshot: cannot read the frame");
            return;
        };
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let start = (y * row) as usize;
            pixels.extend_from_slice(&mapped[start..start + (width * 4) as usize]);
        }
        drop(mapped);
        buffer.unmap();
        for alpha in pixels.iter_mut().skip(3).step_by(4) {
            *alpha = 255; // the screen is opaque
        }
        if super::texture::save_image(&Image { width, height, pixels }, path) {
            crate::info!("Screenshot: {}", path.display());
        }
    }
}

fn present_mode(caps: &wgpu::SurfaceCapabilities, vsync: bool) -> wgpu::PresentMode {
    if vsync {
        return wgpu::PresentMode::Fifo;
    }
    [wgpu::PresentMode::Immediate, wgpu::PresentMode::Mailbox]
        .into_iter()
        .find(|m| caps.present_modes.contains(m))
        .unwrap_or(wgpu::PresentMode::Fifo)
}

fn begin_pass<'a>(encoder: &'a mut wgpu::CommandEncoder, views: &[&wgpu::TextureView], load: wgpu::LoadOp<wgpu::Color>) -> wgpu::RenderPass<'a> {
    let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = views
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })
        })
        .collect();
    encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &attachments, ..Default::default() })
        .forget_lifetime()
}

// ---------------------------------------------------------------- what the rest of the engine asks for

/// Starts the renderer for the window (false, logged, if there is no usable GPU).
pub(crate) fn start(window: Arc<winit::window::Window>, vsync: bool, linear: bool) -> bool {
    match Renderer::new(window, vsync, linear) {
        Some(r) => {
            super::gpu::attach(Some((&r.device, &r.queue, r.linear)));
            RENDERER.with(|slot| *slot.borrow_mut() = Some(r));
            super::gpu::started();
            true
        }
        None => false,
    }
}

pub(crate) fn stop() {
    super::gpu::stopping();
    #[cfg(feature = "3d")]
    super::model::renderer3d::stop();
    super::gpu::attach(None);
    RENDERER.with(|slot| {
        if let Some(r) = slot.borrow_mut().take() {
            let _ = r.device.poll(wgpu::PollType::wait_indefinitely());
        }
    });
}

/// Each frame: before the game draws.
pub(crate) fn begin_frame() {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.clear = colors::BLACK;
        f.fills.clear();
    });
    sprite::reset();
    #[cfg(feature = "3d")]
    super::model::reset();
}

/// Each frame: renders and presents it.
pub(crate) fn end_frame(real_dt: f32) {
    light::advance_flash(real_dt);
    if sprite::in_target_draw() {
        crate::warn!("RenderTexture::begin without its end this frame");
        sprite::end_target_draw();
    }
    if with_renderer(|r| r.end_frame()).is_none() {
        sprite::reset();
    }
}

/// Fills the screen with a colour, covering everything drawn before it this frame.
pub(crate) fn clear_screen(color: Color) {
    if sprite::in_target_draw() {
        sprite::clear_target_draw(color);
        return;
    }
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.clear = color;
        f.fills.clear();
    });
    sprite::STATE.with(|s| s.borrow_mut().queue.clear());
    #[cfg(feature = "3d")]
    super::model::reset();
}

/// Covers the whole logical screen (or an area of it) with `color`, blending by its alpha (scene fades).
pub(crate) fn fill(color: Color, area: Option<Rect>) {
    if color.a <= 0.0 || area.is_some_and(|a| a.width <= 0.0 || a.height <= 0.0) {
        return;
    }
    FRAME.with(|f| f.borrow_mut().fills.push(Fill { tint: color, area }));
}

pub(crate) fn request_screenshot(path: PathBuf) {
    if !has_renderer() {
        crate::warn!("screen::screenshot: there is no window yet");
        return;
    }
    FRAME.with(|f| f.borrow_mut().screenshot = Some(path));
}

pub(crate) fn resize(width: u32, height: u32) {
    with_renderer(|r| r.resize(width, height));
}

pub(crate) fn set_vsync(vsync: bool) {
    with_renderer(|r| r.set_vsync(vsync));
}

/// The largest texture side the GPU takes (2048 before there is one).
#[cfg_attr(not(feature = "debug"), allow(dead_code))]
pub(crate) fn max_texture_side() -> usize {
    with_renderer(|r| r.device.limits().max_texture_dimension_2d as usize).unwrap_or(2048)
}
