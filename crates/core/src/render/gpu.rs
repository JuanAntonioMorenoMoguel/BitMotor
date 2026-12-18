//! The GPU, for games that draw their own way (a CustomRenderer). It is wgpu underneath (Vulkan, Metal, DX12),
//! with shaders in WGSL. A shader file can hold the vertex and the fragment entry points together, and the
//! resources go in these groups, shared by every stage of a pipeline:
//!     @group(0) @binding(0)        Globals (uniform, below)        @group(0) @binding(n)   Frame::push(n, ..)
//!     @group(1) @binding(2s)       the texture of slot s           @group(1) @binding(2s+1) its sampler
//!     @group(2) @binding(s)        Frame::bind_storage(s, ..) (var<storage, read>)
//!     @group(3) @binding(i)        compute only: what Frame::begin_compute writes, the targets first, then the
//!                                  buffers (texture_storage_2d<.., write> and var<storage, read_write>)
//!
//!     let vertex = Shader::load("shaders/shapes.wgsl", ShaderStage::Vertex);
//!     let fragment = Shader::load("shaders/shapes.wgsl", ShaderStage::Fragment);
//!     let shapes = Pipeline::new(&PipelineInfo { vertex, fragment, blending: Blend::Alpha, ..Default::default() });
//!     let instances = Buffer::new(BufferUsage::Storage, 1 << 20);
//!     let scene = Target::screen_sized(TargetFormat::Rgba16F, 1.0, Filter::Linear);  // follows the screen
//!
//! Differences from the C++ BitMotor (SDL_GPU): shaders are WGSL, not SPIR-V; a resource has one place for every
//! stage, so the stage arguments are gone; ShaderResources is not needed (the shader itself is read).

use super::renderer::{self, Renderer};
use super::sprite::{Layer, SpriteBatch, ALL_LAYERS};
use super::texture::{Filter, Texture};
use crate::colors::Color;
use crate::math::{Vec2, Vec4};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use wgpu::naga;

const UNIFORM_SLOT: u64 = 256;
const UNIFORM_SLOTS: u64 = 4096;
const MAX_SLOTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderStage {
    Vertex,
    Fragment,
    Compute,
}

// ---------------------------------------------------------------- the device, shared with the renderer

struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    linear: bool,
    nearest: wgpu::Sampler,
    smooth: wgpu::Sampler,
    uniforms: wgpu::Buffer,
}

thread_local! {
    static DEVICE: RefCell<Option<Rc<Device>>> = const { RefCell::new(None) };
    static UNIFORM_DATA: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static PENDING: RefCell<Vec<Upload>> = const { RefCell::new(Vec::new()) };
    static GLOBAL_VALUES: RefCell<[[f32; 4]; 13]> = const { RefCell::new([[0.0; 4]; 13]) };
    static GLOBALS: Cell<Globals> = Cell::new(Globals::default());
    static CUSTOM: RefCell<Option<Rc<RefCell<dyn CustomRenderer>>>> = const { RefCell::new(None) };
    static PENDING_RENDERER: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    static LAST_SIZE: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

fn device() -> Option<Rc<Device>> {
    DEVICE.with(|d| d.borrow().clone())
}

pub(crate) fn attach(device: Option<(&wgpu::Device, &wgpu::Queue, bool)>) {
    let made = device.map(|(device, queue, linear)| {
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: filter,
                min_filter: filter,
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                lod_max_clamp: 0.0,
                ..Default::default()
            })
        };
        Rc::new(Device {
            device: device.clone(),
            queue: queue.clone(),
            linear,
            nearest: sampler(wgpu::FilterMode::Nearest),
            smooth: sampler(wgpu::FilterMode::Linear),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu uniforms"),
                size: UNIFORM_SLOT * UNIFORM_SLOTS,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        })
    });
    DEVICE.with(|d| *d.borrow_mut() = made);
    if device.is_none() {
        PENDING.with(|p| p.borrow_mut().clear());
    }
}

/// The wgpu device and queue (None before the window opens), to call wgpu directly.
pub fn native() -> Option<(wgpu::Device, wgpu::Queue)> {
    device().map(|d| (d.device.clone(), d.queue.clone()))
}

// ---------------------------------------------------------------- globals

/// What every shader can read at @group(0) @binding(0) (256 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Globals {
    /// time::total, delta, real seconds, frame number.
    pub time: f32,
    pub delta: f32,
    pub real_time: f32,
    pub frame: f32,
    /// The game's screen (screen::size, logical pixels), and 1 / its size.
    pub width: f32,
    pub height: f32,
    pub pixel_width: f32,
    pub pixel_height: f32,
    /// input::mouse, screen pixels.
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub unused0: f32,
    pub unused1: f32,
    /// gpu::set_global.
    pub values: [[f32; 4]; 13],
}

const _: () = assert!(std::mem::size_of::<Globals>() == 256);

/// Sets Globals::values[index] (0..12) for every shader, from now on.
pub fn set_global(index: usize, value: Vec4) {
    if index >= 13 {
        crate::warn!("gpu::set_global: index {index} is not 0..12");
        return;
    }
    GLOBAL_VALUES.with(|g| g.borrow_mut()[index] = [value.x, value.y, value.z, value.w]);
}

pub fn global(index: usize) -> Vec4 {
    GLOBAL_VALUES.with(|g| g.borrow().get(index).map_or(Vec4::ZERO, |v| Vec4::new(v[0], v[1], v[2], v[3])))
}

/// This frame's globals as the shaders get them.
pub fn current_globals() -> Globals {
    GLOBALS.with(Cell::get)
}

fn update_globals() -> Globals {
    // The game's screen (screen::size: logical pixels), as input::mouse and the sprites use, whatever the
    // window's real size: shaders place things in the same units as the game.
    let screen = crate::screen::size();
    let (width, height) = (screen.x.max(1.0), screen.y.max(1.0));
    let mouse = crate::input::mouse();
    let g = Globals {
        time: crate::time::total() as f32,
        delta: crate::time::delta(),
        real_time: crate::time::real_total() as f32,
        frame: crate::time::frame() as f32,
        width,
        height,
        pixel_width: 1.0 / width,
        pixel_height: 1.0 / height,
        mouse_x: mouse.x,
        mouse_y: mouse.y,
        unused0: 0.0,
        unused1: 0.0,
        values: GLOBAL_VALUES.with(|v| *v.borrow()),
    };
    GLOBALS.with(|c| c.set(g));
    g
}

/// Puts up to 256 bytes in this frame's uniform ring; its offset, or None when it is full.
fn push_uniform(bytes: &[u8]) -> Option<u32> {
    UNIFORM_DATA.with(|u| {
        let mut u = u.borrow_mut();
        if u.len() as u64 + UNIFORM_SLOT > UNIFORM_SLOT * UNIFORM_SLOTS {
            return None;
        }
        let offset = u.len() as u32;
        let take = bytes.len().min(UNIFORM_SLOT as usize);
        u.extend_from_slice(&bytes[..take]);
        u.resize(offset as usize + UNIFORM_SLOT as usize, 0);
        Some(offset)
    })
}

// ---------------------------------------------------------------- shaders

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Uniform,
    Storage { read_only: bool },
    Texture { sample: wgpu::TextureSampleType, dimension: wgpu::TextureViewDimension, multi: bool },
    Sampler { comparison: bool },
    StorageTexture { format: wgpu::TextureFormat, access: wgpu::StorageTextureAccess, dimension: wgpu::TextureViewDimension },
}

type Bindings = BTreeMap<(u32, u32), Kind>;

/// What a WGSL source gives for one entry point. Replaced as a whole when its file is reloaded.
struct Compiled {
    entry: String,
    source: String,
    bindings: Bindings,
    workgroup: [u32; 3],
    module: RefCell<Option<wgpu::ShaderModule>>,
}

struct ShaderData {
    name: String,
    stage: ShaderStage,
    /// The entry point asked for (None: the first of the stage).
    wanted: Option<String>,
    /// Grows with every reload: pipelines that use it remake themselves on their next bind.
    version: Cell<u32>,
    compiled: RefCell<Rc<Compiled>>,
}

impl ShaderData {
    fn compiled(&self) -> Rc<Compiled> {
        self.compiled.borrow().clone()
    }
}

/// A shader stage: an entry point of a WGSL file.
#[derive(Clone, Default)]
pub struct Shader(Option<Rc<ShaderData>>);

fn dimension(d: naga::ImageDimension, arrayed: bool) -> wgpu::TextureViewDimension {
    use wgpu::TextureViewDimension as V;
    match (d, arrayed) {
        (naga::ImageDimension::D1, _) => V::D1,
        (naga::ImageDimension::D2, false) => V::D2,
        (naga::ImageDimension::D2, true) => V::D2Array,
        (naga::ImageDimension::D3, _) => V::D3,
        (naga::ImageDimension::Cube, false) => V::Cube,
        (naga::ImageDimension::Cube, true) => V::CubeArray,
    }
}

fn storage_format(f: naga::StorageFormat) -> Option<wgpu::TextureFormat> {
    use naga::StorageFormat as S;
    use wgpu::TextureFormat as T;
    Some(match f {
        S::Rgba8Unorm => T::Rgba8Unorm,
        S::Rgba16Float => T::Rgba16Float,
        S::Rgba32Float => T::Rgba32Float,
        S::R32Float => T::R32Float,
        S::R32Uint => T::R32Uint,
        S::Rgba8Snorm => T::Rgba8Snorm,
        S::Rg32Float => T::Rg32Float,
        S::Rgba32Uint => T::Rgba32Uint,
        _ => return None,
    })
}

/// The resources the entry point uses (a file may declare more for its other entry points).
fn reflect(module: &naga::Module, uses: &naga::valid::FunctionInfo, name: &str) -> Bindings {
    let mut out = Bindings::new();
    for (handle, var) in module.global_variables.iter() {
        let Some(b) = &var.binding else { continue };
        if uses[handle].is_empty() {
            continue;
        }
        let kind = match var.space {
            naga::AddressSpace::Uniform => Kind::Uniform,
            naga::AddressSpace::Storage { access } => Kind::Storage { read_only: !access.contains(naga::StorageAccess::STORE) },
            naga::AddressSpace::Handle => match &module.types[var.ty].inner {
                naga::TypeInner::Sampler { comparison } => Kind::Sampler { comparison: *comparison },
                naga::TypeInner::Image { dim, arrayed, class } => match class {
                    naga::ImageClass::Sampled { kind, multi } => Kind::Texture {
                        sample: match kind {
                            naga::ScalarKind::Sint => wgpu::TextureSampleType::Sint,
                            naga::ScalarKind::Uint => wgpu::TextureSampleType::Uint,
                            _ => wgpu::TextureSampleType::Float { filterable: true },
                        },
                        dimension: dimension(*dim, *arrayed),
                        multi: *multi,
                    },
                    naga::ImageClass::Depth { multi } => {
                        Kind::Texture { sample: wgpu::TextureSampleType::Depth, dimension: dimension(*dim, *arrayed), multi: *multi }
                    }
                    naga::ImageClass::Storage { format, access } => {
                        let Some(format) = storage_format(*format) else {
                            crate::warn!("Shader {name}: storage texture format {format:?} is not supported");
                            continue;
                        };
                        let access = if access.contains(naga::StorageAccess::LOAD | naga::StorageAccess::STORE) {
                            wgpu::StorageTextureAccess::ReadWrite
                        } else if access.contains(naga::StorageAccess::STORE) {
                            wgpu::StorageTextureAccess::WriteOnly
                        } else {
                            wgpu::StorageTextureAccess::ReadOnly
                        };
                        Kind::StorageTexture { format, access, dimension: dimension(*dim, *arrayed) }
                    }
                    naga::ImageClass::External => continue,
                },
                _ => continue,
            },
            _ => continue,
        };
        out.insert((b.group, b.binding), kind);
    }
    out
}

impl Shader {
    /// A WGSL file (relative paths: files::asset_path), at its first entry point of `stage`. Empty (and a log
    /// error) if it cannot be read or has errors.
    pub fn load(path: impl AsRef<Path>, stage: ShaderStage) -> Shader {
        Self::load_from(path.as_ref(), stage, None)
    }

    /// A WGSL file, at the entry point called `entry`.
    pub fn load_entry(path: impl AsRef<Path>, stage: ShaderStage, entry: &str) -> Shader {
        Self::load_from(path.as_ref(), stage, Some(entry))
    }

    fn load_from(path: &Path, stage: ShaderStage, entry: Option<&str>) -> Shader {
        let full = if path.is_absolute() { path.to_path_buf() } else { crate::files::asset_path(path) };
        let Some(source) = crate::files::read(&full) else {
            crate::error!("Shader {}: cannot read the file", path.display());
            return Shader::default();
        };
        let shader = Self::entry(&source, stage, entry, &path.file_name().unwrap_or_default().to_string_lossy());
        if let Some(data) = &shader.0 {
            reload::watch(&full, data);
        }
        shader
    }

    /// WGSL text, at its first entry point of `stage`.
    pub fn from_wgsl(source: &str, stage: ShaderStage, name: &str) -> Shader {
        Self::entry(source, stage, None, name)
    }

    /// WGSL text, at the entry point called `entry`.
    pub fn from_wgsl_entry(source: &str, stage: ShaderStage, entry: &str, name: &str) -> Shader {
        Self::entry(source, stage, Some(entry), name)
    }

    fn entry(source: &str, stage: ShaderStage, entry: Option<&str>, name: &str) -> Shader {
        let Some(compiled) = compile(source, stage, entry, name) else { return Shader::default() };
        Shader(Some(Rc::new(ShaderData {
            name: name.to_string(),
            stage,
            wanted: entry.map(str::to_string),
            version: Cell::new(0),
            compiled: RefCell::new(Rc::new(compiled)),
        })))
    }

    /// BitMotor's own vertex shader for Frame::fullscreen: one triangle over the whole target, with the
    /// texture coordinate (0,0 at the top left) at location 0.
    pub fn fullscreen() -> Shader {
        Self::from_wgsl(FULLSCREEN, ShaderStage::Vertex, "fullscreen")
    }

    pub fn stage(&self) -> Option<ShaderStage> {
        self.0.as_ref().map(|d| d.stage)
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    fn module(data: &ShaderData, device: &wgpu::Device) -> wgpu::ShaderModule {
        let compiled = data.compiled();
        let mut module = compiled.module.borrow_mut();
        module
            .get_or_insert_with(|| {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(&data.name),
                    source: wgpu::ShaderSource::Wgsl(compiled.source.clone().into()),
                })
            })
            .clone()
    }
}

/// Parses and checks WGSL, and reflects what the entry point uses. None (and a log error) if it has errors.
fn compile(source: &str, stage: ShaderStage, entry: Option<&str>, name: &str) -> Option<Compiled> {
    let module = match naga::front::wgsl::parse_str(source) {
        Ok(m) => m,
        Err(e) => {
            crate::error!("Shader {name}: {}", e.emit_to_string(source).trim_end());
            return None;
        }
    };
    let wanted = match stage {
        ShaderStage::Vertex => naga::ShaderStage::Vertex,
        ShaderStage::Fragment => naga::ShaderStage::Fragment,
        ShaderStage::Compute => naga::ShaderStage::Compute,
    };
    let Some(index) = module.entry_points.iter().position(|p| p.stage == wanted && entry.is_none_or(|e| p.name == e)) else {
        crate::error!("Shader {name}: no {stage:?} entry point{}", entry.map(|e| format!(" called {e}")).unwrap_or_default());
        return None;
    };
    let info = match naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module) {
        Ok(i) => i,
        Err(e) => {
            crate::error!("Shader {name}: {}", e.emit_to_string(source).trim_end());
            return None;
        }
    };
    let point = &module.entry_points[index];
    Some(Compiled {
        entry: point.name.clone(),
        source: source.to_string(),
        bindings: reflect(&module, info.get_entry_point(index), name),
        workgroup: point.workgroup_size,
        module: RefCell::new(None),
    })
}

/// Shaders loaded from files are reloaded when the file changes (debug builds, while the source is there):
/// the pipelines that use them remake themselves on their next bind. A file with errors keeps the old code.
mod reload {
    use super::*;
    use crate::files::FileChanged;
    use std::path::PathBuf;
    use std::rc::Weak;

    thread_local! {
        static WATCHED: RefCell<Vec<(PathBuf, Weak<ShaderData>)>> = const { RefCell::new(Vec::new()) };
        static SUBSCRIPTION: RefCell<Option<crate::Subscription>> = const { RefCell::new(None) };
    }

    fn normal(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    pub(super) fn watch(path: &Path, shader: &Rc<ShaderData>) {
        if !cfg!(debug_assertions) || !path.is_file() {
            return;
        }
        WATCHED.with(|w| w.borrow_mut().push((normal(path), Rc::downgrade(shader))));
        crate::files::watch(path);
        SUBSCRIPTION.with(|s| {
            s.borrow_mut().get_or_insert_with(|| crate::events::on(|e: &FileChanged| {
                changed(&e.path);
            }));
        });
    }

    /// Reloads the shaders made from `path`; true if any was.
    pub(super) fn changed(path: &Path) -> bool {
        let path = normal(path);
        let shaders: Vec<Rc<ShaderData>> = WATCHED.with(|w| {
            let mut w = w.borrow_mut();
            w.retain(|(_, s)| s.strong_count() > 0);
            w.iter().filter(|(p, _)| *p == path).filter_map(|(_, s)| s.upgrade()).collect()
        });
        if shaders.is_empty() {
            return false;
        }
        let Some(source) = crate::files::read(&path) else { return false };
        // One message for a file with errors, not one per shader made from it.
        if let Err(e) = naga::front::wgsl::parse_str(&source) {
            crate::error!("Shader {} not reloaded: {}", path.display(), e.emit_to_string(&source).trim_end());
            return false;
        }
        let mut any = false;
        for shader in shaders {
            let Some(compiled) = compile(&source, shader.stage, shader.wanted.as_deref(), &shader.name) else { continue };
            *shader.compiled.borrow_mut() = Rc::new(compiled);
            shader.version.set(shader.version.get() + 1);
            any = true;
        }
        if any {
            crate::info!("Shader reloaded: {}", path.file_name().unwrap_or_default().to_string_lossy());
        }
        any
    }
}

const FULLSCREEN: &str = r#"
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}
"#;

// ---------------------------------------------------------------- pipelines

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetFormat {
    /// 8 bits per channel, like the screen.
    #[default]
    Rgba8,
    /// Half floats: HDR colours, values above 1.
    Rgba16F,
    /// Full floats: data.
    Rgba32F,
    /// One float.
    R32F,
}

impl TargetFormat {
    fn wgpu(self, linear: bool) -> wgpu::TextureFormat {
        match self {
            TargetFormat::Rgba8 if linear => wgpu::TextureFormat::Rgba8UnormSrgb,
            TargetFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
            TargetFormat::Rgba16F => wgpu::TextureFormat::Rgba16Float,
            TargetFormat::Rgba32F => wgpu::TextureFormat::Rgba32Float,
            TargetFormat::R32F => wgpu::TextureFormat::R32Float,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    /// Replaces what is there.
    None,
    /// Straight alpha over what is there.
    #[default]
    Alpha,
    /// The colour already times its alpha.
    Premultiplied,
    /// Adds light.
    Additive,
    /// Darkens: ink, shadows.
    Multiply,
}

fn blend_state(blend: Blend) -> Option<wgpu::BlendState> {
    use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as Op};
    let alpha = C { src_factor: F::One, dst_factor: F::OneMinusSrcAlpha, operation: Op::Add };
    let color = |src, dst| C { src_factor: src, dst_factor: dst, operation: Op::Add };
    Some(match blend {
        Blend::None => return None,
        Blend::Alpha => wgpu::BlendState { color: color(F::SrcAlpha, F::OneMinusSrcAlpha), alpha },
        Blend::Premultiplied => wgpu::BlendState { color: color(F::One, F::OneMinusSrcAlpha), alpha },
        Blend::Additive => wgpu::BlendState { color: color(F::SrcAlpha, F::One), alpha: color(F::Zero, F::One) },
        Blend::Multiply => wgpu::BlendState { color: color(F::Dst, F::OneMinusSrcAlpha), alpha },
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Topology {
    #[default]
    Triangles,
    TriangleStrip,
    Lines,
    LineStrip,
    Points,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VertexFormat {
    Float,
    #[default]
    Float2,
    Float3,
    Float4,
    UByte4Norm,
}

/// One field of a vertex in a vertex buffer, at `location` in the vertex shader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VertexAttribute {
    pub format: VertexFormat,
    pub location: u32,
    /// Bytes from the start of the vertex.
    pub offset: u64,
}

#[derive(Clone)]
pub struct PipelineInfo {
    pub vertex: Shader,
    pub fragment: Shader,
    /// The formats of the targets it draws into, in order (Frame::begin_many with as many targets).
    pub targets: Vec<TargetFormat>,
    pub blending: Blend,
    pub topology: Topology,
    /// Empty: no vertex buffer (the shader builds its vertices from vertex_index, or reads a storage buffer).
    pub attributes: Vec<VertexAttribute>,
    /// Bytes per vertex.
    pub vertex_stride: u64,
}

impl Default for PipelineInfo {
    fn default() -> Self {
        Self {
            vertex: Shader::default(),
            fragment: Shader::default(),
            targets: vec![TargetFormat::Rgba8],
            blending: Blend::Alpha,
            topology: Topology::Triangles,
            attributes: Vec::new(),
            vertex_stride: 0,
        }
    }
}

struct Layouts {
    groups: Vec<Option<(wgpu::BindGroupLayout, Vec<(u32, Kind)>)>>,
}

fn make_layouts(device: &wgpu::Device, bindings: &Bindings, visibility: wgpu::ShaderStages, name: &str) -> Option<Layouts> {
    let top = bindings.keys().map(|k| k.0).max().map_or(0, |g| g as usize + 1);
    if top > 4 {
        crate::error!("{name}: only @group(0) to @group(3) are used by BitMotor");
        return None;
    }
    let mut groups = Vec::new();
    for g in 0..top as u32 {
        let entries: Vec<(u32, Kind)> = bindings.iter().filter(|(k, _)| k.0 == g).map(|(k, v)| (k.1, *v)).collect();
        if entries.is_empty() {
            groups.push(None);
            continue;
        }
        let layout_entries: Vec<wgpu::BindGroupLayoutEntry> = entries
            .iter()
            .map(|(binding, kind)| wgpu::BindGroupLayoutEntry {
                binding: *binding,
                visibility,
                ty: match *kind {
                    Kind::Uniform => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    Kind::Storage { read_only } => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    Kind::Texture { sample, dimension, multi } => {
                        wgpu::BindingType::Texture { sample_type: sample, view_dimension: dimension, multisampled: multi }
                    }
                    Kind::Sampler { comparison } => wgpu::BindingType::Sampler(if comparison {
                        wgpu::SamplerBindingType::Comparison
                    } else {
                        wgpu::SamplerBindingType::Filtering
                    }),
                    Kind::StorageTexture { format, access, dimension } => {
                        wgpu::BindingType::StorageTexture { access, format, view_dimension: dimension }
                    }
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(name), entries: &layout_entries });
        groups.push(Some((layout, entries)));
    }
    Some(Layouts { groups })
}

fn merge(a: &Bindings, b: &Bindings, name: &str) -> Option<Bindings> {
    let mut out = a.clone();
    for (k, v) in b {
        if let Some(old) = out.get(k) {
            if old != v {
                crate::error!("{name}: @group({}) @binding({}) is a different thing in each stage", k.0, k.1);
                return None;
            }
        }
        out.insert(*k, *v);
    }
    Some(out)
}

struct PipelineData {
    pipeline: wgpu::RenderPipeline,
    layouts: Layouts,
}

struct PipelineHandle {
    info: PipelineInfo,
    built: RefCell<Rc<PipelineData>>,
    versions: Cell<[u32; 2]>,
}

fn version(shader: &Shader) -> u32 {
    shader.0.as_ref().map_or(0, |d| d.version.get())
}

/// A vertex and a fragment shader ready to draw.
#[derive(Clone, Default)]
pub struct Pipeline(Option<Rc<PipelineHandle>>);

impl PipelineHandle {
    /// The pipeline, remade first if a shader was reloaded (the old one stays if the new one fails).
    fn current(&self) -> Rc<PipelineData> {
        let now = [version(&self.info.vertex), version(&self.info.fragment)];
        if now != self.versions.get() {
            self.versions.set(now);
            if let Some(data) = Pipeline::build(&self.info) {
                *self.built.borrow_mut() = Rc::new(data);
            }
        }
        self.built.borrow().clone()
    }
}

impl Pipeline {
    /// Empty (and a log error) if the shaders are missing, there is no GPU yet or wgpu refuses it.
    pub fn new(info: &PipelineInfo) -> Pipeline {
        let versions = [version(&info.vertex), version(&info.fragment)];
        Pipeline(Self::build(info).map(|data| Rc::new(PipelineHandle { info: info.clone(), built: RefCell::new(Rc::new(data)), versions: Cell::new(versions) })))
    }

    fn build(info: &PipelineInfo) -> Option<PipelineData> {
        let (Some(vertex), Some(fragment)) = (&info.vertex.0, &info.fragment.0) else {
            crate::error!("Pipeline::new: it needs a vertex and a fragment shader");
            return None;
        };
        if vertex.stage != ShaderStage::Vertex || fragment.stage != ShaderStage::Fragment {
            crate::error!("Pipeline::new: the shaders are not a vertex and a fragment shader");
            return None;
        }
        let Some(gpu) = device() else {
            crate::error!("Pipeline::new: the GPU is not ready yet (make pipelines in CustomRenderer::init)");
            return None;
        };
        let name = format!("{} + {}", vertex.name, fragment.name);
        let (vc, fc) = (vertex.compiled(), fragment.compiled());
        let Some(bindings) = merge(&vc.bindings, &fc.bindings, &name) else { return None };
        let Some(layouts) = make_layouts(&gpu.device, &bindings, wgpu::ShaderStages::VERTEX_FRAGMENT, &name) else {
            return None;
        };
        let refs: Vec<Option<&wgpu::BindGroupLayout>> = layouts.groups.iter().map(|g| g.as_ref().map(|(l, _)| l)).collect();
        let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&name),
            bind_group_layouts: &refs,
            immediate_size: 0,
        });
        let attributes: Vec<wgpu::VertexAttribute> = info
            .attributes
            .iter()
            .map(|a| wgpu::VertexAttribute {
                format: match a.format {
                    VertexFormat::Float => wgpu::VertexFormat::Float32,
                    VertexFormat::Float2 => wgpu::VertexFormat::Float32x2,
                    VertexFormat::Float3 => wgpu::VertexFormat::Float32x3,
                    VertexFormat::Float4 => wgpu::VertexFormat::Float32x4,
                    VertexFormat::UByte4Norm => wgpu::VertexFormat::Unorm8x4,
                },
                offset: a.offset,
                shader_location: a.location,
            })
            .collect();
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: info.vertex_stride,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let targets: Vec<Option<wgpu::ColorTargetState>> = info
            .targets
            .iter()
            .map(|t| {
                Some(wgpu::ColorTargetState {
                    format: t.wgpu(gpu.linear),
                    blend: blend_state(info.blending),
                    write_mask: wgpu::ColorWrites::ALL,
                })
            })
            .collect();
        let strip = matches!(info.topology, Topology::TriangleStrip | Topology::LineStrip);
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(&name),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &Shader::module(vertex, &gpu.device),
                entry_point: Some(&vc.entry),
                compilation_options: Default::default(),
                buffers: if info.attributes.is_empty() { &[] } else { &buffers },
            },
            primitive: wgpu::PrimitiveState {
                topology: match info.topology {
                    Topology::Triangles => wgpu::PrimitiveTopology::TriangleList,
                    Topology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
                    Topology::Lines => wgpu::PrimitiveTopology::LineList,
                    Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
                    Topology::Points => wgpu::PrimitiveTopology::PointList,
                },
                strip_index_format: strip.then_some(wgpu::IndexFormat::Uint32),
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &Shader::module(fragment, &gpu.device),
                entry_point: Some(&fc.entry),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            crate::error!("Pipeline {name}: {e}");
            return None;
        }
        Some(PipelineData { pipeline, layouts })
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

struct ComputeData {
    pipeline: wgpu::ComputePipeline,
    layouts: Layouts,
    #[allow(dead_code)]
    workgroup: [u32; 3],
}

struct ComputeHandle {
    shader: Shader,
    built: RefCell<Rc<ComputeData>>,
    version: Cell<u32>,
}

impl ComputeHandle {
    /// The pipeline, remade first if its shader was reloaded (the old one stays if the new one fails).
    fn current(&self) -> Rc<ComputeData> {
        let now = version(&self.shader);
        if now != self.version.get() {
            self.version.set(now);
            if let Some(data) = ComputePipeline::build(&self.shader) {
                *self.built.borrow_mut() = Rc::new(data);
            }
        }
        self.built.borrow().clone()
    }
}

/// A compute shader ready to run: Frame::begin_compute, bind_compute, dispatch.
#[derive(Clone, Default)]
pub struct ComputePipeline(Option<Rc<ComputeHandle>>);

impl ComputePipeline {
    /// Empty (and a log error) if the shader is not a compute shader or wgpu refuses it.
    pub fn new(compute: &Shader) -> ComputePipeline {
        let v = version(compute);
        ComputePipeline(Self::build(compute).map(|data| Rc::new(ComputeHandle { shader: compute.clone(), built: RefCell::new(Rc::new(data)), version: Cell::new(v) })))
    }

    fn build(compute: &Shader) -> Option<ComputeData> {
        let Some(shader) = &compute.0 else {
            crate::error!("ComputePipeline::new: no shader");
            return None;
        };
        if shader.stage != ShaderStage::Compute {
            crate::error!("ComputePipeline::new: {} is not a compute shader", shader.name);
            return None;
        }
        let Some(gpu) = device() else {
            crate::error!("ComputePipeline::new: the GPU is not ready yet");
            return None;
        };
        let compiled = shader.compiled();
        let Some(layouts) = make_layouts(&gpu.device, &compiled.bindings, wgpu::ShaderStages::COMPUTE, &shader.name) else {
            return None;
        };
        let refs: Vec<Option<&wgpu::BindGroupLayout>> = layouts.groups.iter().map(|g| g.as_ref().map(|(l, _)| l)).collect();
        let layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&shader.name),
            bind_group_layouts: &refs,
            immediate_size: 0,
        });
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = gpu.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(&shader.name),
            layout: Some(&layout),
            module: &Shader::module(shader, &gpu.device),
            entry_point: Some(&compiled.entry),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            crate::error!("ComputePipeline {}: {e}", shader.name);
            return None;
        }
        Some(ComputeData { pipeline, layouts, workgroup: compiled.workgroup })
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

// ---------------------------------------------------------------- buffers

/// Every buffer can also be written by compute shaders, so a simulation can fill what a draw then uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferUsage {
    /// Frame::bind_vertices.
    Vertex,
    /// Frame::bind_indices (32-bit indices).
    Index,
    /// Read by shaders: Frame::bind_storage.
    Storage,
}

struct BufferData {
    usage: BufferUsage,
    size: Cell<u64>,
    gpu: RefCell<Option<wgpu::Buffer>>,
}

struct Upload {
    staging: wgpu::Buffer,
    into: wgpu::Buffer,
    offset: u64,
    size: u64,
}

#[derive(Clone)]
pub struct Buffer(Option<Rc<BufferData>>);

impl Default for Buffer {
    fn default() -> Self {
        Buffer(None)
    }
}

impl PartialEq for Buffer {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

fn align4(n: u64) -> u64 {
    (n + 3) & !3
}

impl Buffer {
    pub fn new(usage: BufferUsage, bytes: usize) -> Buffer {
        Buffer(Some(Rc::new(BufferData { usage, size: Cell::new(align4(bytes.max(4) as u64)), gpu: RefCell::new(None) })))
    }

    fn native(&self) -> Option<wgpu::Buffer> {
        let data = self.0.as_ref()?;
        let gpu = device()?;
        let mut slot = data.gpu.borrow_mut();
        if slot.as_ref().is_none_or(|b| b.size() != data.size.get()) {
            let usage = match data.usage {
                BufferUsage::Vertex => wgpu::BufferUsages::VERTEX,
                BufferUsage::Index => wgpu::BufferUsages::INDEX,
                BufferUsage::Storage => wgpu::BufferUsages::empty(),
            } | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC;
            *slot = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: data.size.get(),
                usage,
                mapped_at_creation: false,
            }));
        }
        slot.clone()
    }

    /// Copies `bytes` to the GPU at `offset`. Uploads wait, in order, until the next pass starts
    /// (Frame::begin) or the next frame. A buffer too small grows to fit (what it held before is lost).
    /// The copy is done in steps of 4 bytes: up to 3 bytes after it may become 0.
    pub fn upload(&self, bytes: &[u8], offset: usize) {
        let Some(data) = &self.0 else { return };
        if bytes.is_empty() {
            return;
        }
        let offset = (offset as u64) & !3;
        let size = align4(bytes.len() as u64);
        if offset + size > data.size.get() {
            data.size.set(align4((offset + size).next_power_of_two()));
        }
        let (Some(gpu), Some(into)) = (device(), self.native()) else {
            crate::warn!("Buffer::upload: the GPU is not ready yet");
            return;
        };
        let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("upload"),
            size,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        {
            let mut view = staging.slice(..).get_mapped_range_mut().expect("mapped at creation");
            view.slice(..bytes.len()).copy_from_slice(bytes);
        }
        staging.unmap();
        PENDING.with(|p| p.borrow_mut().push(Upload { staging, into, offset, size }));
    }

    /// The same for a slice of plain values (#[repr(C)] structs of floats).
    pub fn upload_slice<T: bytemuck::Pod>(&self, items: &[T], offset: usize) {
        self.upload(bytemuck::cast_slice(items), offset);
    }

    /// Reads it back from the GPU, waiting for everything sent so far (slow: for tools and tests).
    pub fn readback(&self, out: &mut [u8], offset: usize) -> bool {
        let (Some(gpu), Some(from)) = (device(), self.native()) else { return false };
        let offset = offset as u64;
        let size = align4(out.len() as u64);
        if offset % 4 != 0 || offset + size > from.size() {
            crate::warn!("Buffer::readback: {} bytes at {offset} do not fit", out.len());
            return false;
        }
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        flush_uploads(&mut encoder);
        encoder.copy_buffer_to_buffer(&from, offset, &read, 0, size);
        gpu.queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(view) = read.slice(..).get_mapped_range() else { return false };
        out.copy_from_slice(&view[..out.len()]);
        true
    }

    pub fn size(&self) -> usize {
        self.0.as_ref().map_or(0, |d| d.size.get() as usize)
    }
    pub fn usage(&self) -> Option<BufferUsage> {
        self.0.as_ref().map(|d| d.usage)
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

fn flush_uploads(encoder: &mut wgpu::CommandEncoder) {
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for u in pending {
        if u.offset + u.size <= u.into.size() {
            encoder.copy_buffer_to_buffer(&u.staging, 0, &u.into, u.offset, u.size);
        }
    }
}

// ---------------------------------------------------------------- targets

#[derive(Clone, Copy, Debug, PartialEq)]
enum TargetSize {
    Fixed(u32, u32),
    Scaled(f32),
    External,
}

struct TargetData {
    size: TargetSize,
    format: TargetFormat,
    filter: Filter,
    gpu: RefCell<Option<(wgpu::Texture, wgpu::TextureView)>>,
}

/// An image to draw into and then read from a shader (Frame::bind_target). Compute shaders can also write it
/// (Frame::begin_compute), except Rgba8 targets with Config::linear_color, which are sRGB.
#[derive(Clone, Default)]
pub struct Target(Option<Rc<TargetData>>);

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Target {
    /// A fixed size.
    pub fn new(width: u32, height: u32, format: TargetFormat, filter: Filter) -> Target {
        if width == 0 || height == 0 {
            crate::error!("Target::new: {width}x{height} is empty");
            return Target::default();
        }
        Self::make(TargetSize::Fixed(width, height), format, filter)
    }

    /// `scale` times the screen's size in pixels (screen::pixel_size); it follows it when the window changes.
    pub fn screen_sized(format: TargetFormat, scale: f32, filter: Filter) -> Target {
        Self::make(TargetSize::Scaled(if scale > 0.0 { scale } else { 1.0 }), format, filter)
    }

    fn make(size: TargetSize, format: TargetFormat, filter: Filter) -> Target {
        Target(Some(Rc::new(TargetData { size, format, filter, gpu: RefCell::new(None) })))
    }

    fn external(texture: &wgpu::Texture, view: &wgpu::TextureView) -> Target {
        let t = Self::make(TargetSize::External, TargetFormat::Rgba8, Filter::Nearest);
        *t.0.as_ref().unwrap().gpu.borrow_mut() = Some((texture.clone(), view.clone()));
        t
    }

    fn wanted(&self) -> (u32, u32) {
        let Some(d) = &self.0 else { return (0, 0) };
        match d.size {
            TargetSize::Fixed(w, h) => (w, h),
            TargetSize::Scaled(s) => {
                let p = crate::screen::pixel_size() * s;
                ((p.x.round() as u32).max(1), (p.y.round() as u32).max(1))
            }
            TargetSize::External => d.gpu.borrow().as_ref().map_or((0, 0), |(t, _)| (t.width(), t.height())),
        }
    }

    /// The texture, made (again) at the size it should have now.
    fn native(&self) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        let d = self.0.as_ref()?;
        if d.size == TargetSize::External {
            return d.gpu.borrow().clone();
        }
        let gpu = device()?;
        let (w, h) = self.wanted();
        let mut slot = d.gpu.borrow_mut();
        if slot.as_ref().is_none_or(|(t, _)| t.width() != w || t.height() != h) {
            let format = d.format.wgpu(gpu.linear);
            let storage = format != wgpu::TextureFormat::Rgba8UnormSrgb;
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("target"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST
                    | if storage { wgpu::TextureUsages::STORAGE_BINDING } else { wgpu::TextureUsages::empty() },
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&Default::default());
            *slot = Some((texture, view));
        }
        slot.clone()
    }

    pub fn width(&self) -> u32 {
        self.wanted().0
    }
    pub fn height(&self) -> u32 {
        self.wanted().1
    }
    pub fn size(&self) -> Vec2 {
        let (w, h) = self.wanted();
        Vec2::new(w as f32, h as f32)
    }
    pub fn format(&self) -> TargetFormat {
        self.0.as_ref().map_or_else(TargetFormat::default, |d| d.format)
    }
    pub fn filter(&self) -> Filter {
        self.0.as_ref().map_or(Filter::Nearest, |d| d.filter)
    }
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    /// Saves what it holds to a PNG (waits for the GPU; for tools and tests). Rgba8 targets only.
    pub fn save(&self, path: impl AsRef<Path>) -> bool {
        let path = path.as_ref();
        if self.format() != TargetFormat::Rgba8 {
            crate::warn!("Target::save: only Rgba8 targets can be saved");
            return false;
        }
        let (Some(gpu), Some((texture, _))) = (device(), self.native()) else { return false };
        let (w, h) = (texture.width(), texture.height());
        let row = (w * 4).div_ceil(256) * 256;
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("target save"),
            size: row as u64 * h as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            texture.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(view) = read.slice(..).get_mapped_range() else { return false };
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            pixels.extend_from_slice(&view[y * row as usize..y * row as usize + w as usize * 4]);
        }
        let full = if path.is_absolute() { path.to_path_buf() } else { crate::data::save_file_path(path) };
        super::texture::save_image(&super::texture::Image { width: w, height: h, pixels }, full)
    }
}

/// Two targets that swap every frame: draw into current reading previous (trails, feedback, simulations).
#[derive(Clone, Default)]
pub struct PingPong {
    pub a: Target,
    pub b: Target,
    pub flipped: bool,
}

impl PingPong {
    pub fn new(format: TargetFormat, scale: f32, filter: Filter) -> PingPong {
        PingPong { a: Target::screen_sized(format, scale, filter), b: Target::screen_sized(format, scale, filter), flipped: false }
    }
    pub fn current(&self) -> &Target {
        if self.flipped { &self.b } else { &self.a }
    }
    pub fn previous(&self) -> &Target {
        if self.flipped { &self.a } else { &self.b }
    }
    pub fn swap(&mut self) {
        self.flipped = !self.flipped;
    }
}

// ---------------------------------------------------------------- the custom renderer

/// A game's own renderer, in place of BitMotor's 2D one. BitMotor still owns the window, the scaling of the
/// screen into it, screenshots, VSync and the fades; the renderer draws the frame into Frame::screen.
///     #[derive(Default)]
///     struct InkRenderer { shapes: Pipeline, post: Pipeline, scene: Target }
///     impl Service for InkRenderer {}
///     impl CustomRenderer for InkRenderer {
///         fn init(&mut self) { self.scene = Target::screen_sized(TargetFormat::Rgba16F, 1.0, Filter::Linear); ... }
///         fn render(&mut self, frame: &mut Frame) {
///             frame.begin(&self.scene, Some(colors::WHITE));
///             frame.bind(&self.shapes);
///             frame.bind_storage(0, &self.instances);
///             frame.draw(6, count, 0, 0);
///             frame.end();
///             let screen = frame.screen();
///             frame.begin(&screen, None);
///             frame.bind_target(0, &self.scene);
///             frame.fullscreen(&self.post);
///             frame.draw_2d();                 // BitMotor's sprites, text and UI on top
///             frame.end();
///         }
///     }
///     // in Game::start (or before game::run): gpu::use_renderer(InkRenderer::default());
/// The renderer is also a Service: the game reaches it with services::get::<InkRenderer>().
pub trait CustomRenderer: crate::services::Service {
    /// Once the GPU is ready: create pipelines, buffers and targets here.
    fn init(&mut self) {}
    /// The screen changed size (targets made with Target::screen_sized follow it on their own).
    fn resize(&mut self, _width: u32, _height: u32) {}
    /// Once per frame, after the game's draw. Whatever ends up in frame.screen() is shown.
    fn render(&mut self, frame: &mut Frame);
    /// Before the GPU stops.
    fn shutdown(&mut self) {}
}

/// Draws the game with `renderer` from now on (it is added as a Service). With the GPU running its init is
/// called right away; before the window opens it waits for it.
pub fn use_renderer<R: CustomRenderer>(renderer: R) -> Rc<RefCell<R>> {
    let rc = crate::services::add(renderer);
    let dynamic: Rc<RefCell<dyn CustomRenderer>> = rc.clone();
    CUSTOM.with(|c| *c.borrow_mut() = Some(dynamic));
    LAST_SIZE.with(|s| s.set((0, 0)));
    if device().is_some() {
        rc.borrow_mut().init();
    }
    rc
}

/// Is a CustomRenderer drawing the game?
pub fn has_custom_renderer() -> bool {
    CUSTOM.with(|c| c.borrow().is_some())
}

pub(crate) fn custom_renderer() -> Option<Rc<RefCell<dyn CustomRenderer>>> {
    CUSTOM.with(|c| c.borrow().clone())
}

/// Called by the renderer once the GPU is ready.
pub(crate) fn started() {
    if let Some(f) = PENDING_RENDERER.with(|p| p.borrow_mut().take()) {
        f();
    } else if let Some(r) = custom_renderer() {
        r.borrow_mut().init();
    }
}

/// game::run with a renderer: it is added before Game::start, so the game can use it there.
pub(crate) fn set_pending<R: CustomRenderer>(renderer: R) {
    PENDING_RENDERER.with(|p| *p.borrow_mut() = Some(Box::new(move || {
        use_renderer(renderer);
    })));
}

pub(crate) fn stopping() {
    if let Some(r) = CUSTOM.with(|c| c.borrow_mut().take()) {
        r.borrow_mut().shutdown();
    }
}

/// One frame of a CustomRenderer, from the renderer (which holds the command encoder).
pub(crate) fn render_custom(
    renderer: &Renderer,
    encoder: &mut wgpu::CommandEncoder,
    screen: (&wgpu::Texture, &wgpu::TextureView),
    batches: &[SpriteBatch],
    sprite_offset: u32,
) {
    let Some(custom) = custom_renderer() else { return };
    let (w, h) = (screen.0.width(), screen.0.height());
    if LAST_SIZE.with(|s| s.replace((w, h))) != (w, h) {
        custom.borrow_mut().resize(w, h);
    }
    let globals = update_globals();
    let globals_offset = push_uniform(bytemuck::bytes_of(&globals)).unwrap_or(0);
    let zero = push_uniform(&[]).unwrap_or(0);
    flush_uploads(encoder);
    let mut frame = Frame {
        renderer,
        encoder,
        screen: Target::external(screen.0, screen.1),
        pass: None,
        compute: None,
        first_format: None,
        pipeline: None,
        compute_pipeline: None,
        textures: Default::default(),
        storage: Default::default(),
        uniforms: [None; MAX_SLOTS],
        globals_offset,
        zero_offset: zero,
        writes: Vec::new(),
        batches,
        sprite_offset,
        warned: false,
    };
    // The renderer may be busy (the game holds it borrowed): that frame is skipped.
    match custom.try_borrow_mut() {
        Ok(mut c) => c.render(&mut frame),
        Err(_) => crate::warn!("CustomRenderer: it is borrowed during the draw; this frame is skipped"),
    }
    frame.end();
}

/// Writes this frame's uniforms (before the frame's commands are submitted).
pub(crate) fn finish_frame() {
    let Some(gpu) = device() else { return };
    UNIFORM_DATA.with(|u| {
        let mut u = u.borrow_mut();
        if !u.is_empty() {
            gpu.queue.write_buffer(&gpu.uniforms, 0, &u);
        }
        u.clear();
    });
}

// ---------------------------------------------------------------- the frame

#[derive(Clone)]
enum Bound {
    Target(Target),
    Texture(Texture),
}

/// One frame on the GPU: a sequence of passes, each drawing into one or more targets.
pub struct Frame<'a> {
    renderer: &'a Renderer,
    encoder: &'a mut wgpu::CommandEncoder,
    screen: Target,
    pass: Option<wgpu::RenderPass<'static>>,
    compute: Option<wgpu::ComputePass<'static>>,
    first_format: Option<wgpu::TextureFormat>,
    pipeline: Option<Rc<PipelineData>>,
    compute_pipeline: Option<Rc<ComputeData>>,
    textures: [Option<Bound>; MAX_SLOTS],
    storage: [Option<Buffer>; MAX_SLOTS],
    uniforms: [Option<u32>; MAX_SLOTS],
    globals_offset: u32,
    zero_offset: u32,
    writes: Vec<WriteResource>,
    batches: &'a [SpriteBatch],
    sprite_offset: u32,
    warned: bool,
}

#[derive(Clone)]
enum WriteResource {
    Target(Target),
    Buffer(Buffer),
}

impl Frame<'_> {
    /// The screen at the size the game draws (screen::pixel_size): what is shown, scaled into the window.
    pub fn screen(&self) -> Target {
        self.screen.clone()
    }

    /// Starts a pass into `target` (a clear colour clears it first; without one it keeps what it had).
    pub fn begin(&mut self, target: &Target, clear: Option<Color>) {
        self.begin_many(&[target], clear);
    }

    /// Into several targets at once (a pipeline with as many target formats).
    pub fn begin_many(&mut self, targets: &[&Target], clear: Option<Color>) {
        self.end();
        flush_uploads(self.encoder);
        let views: Vec<(wgpu::Texture, wgpu::TextureView)> = targets.iter().filter_map(|t| t.native()).collect();
        if views.len() != targets.len() || views.is_empty() {
            crate::warn!("Frame::begin: a target is empty");
            return;
        }
        let load = match clear {
            Some(c) => {
                let c = renderer::to_linear(c);
                wgpu::LoadOp::Clear(wgpu::Color { r: c.r as f64, g: c.g as f64, b: c.b as f64, a: c.a as f64 })
            }
            None => wgpu::LoadOp::Load,
        };
        let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = views
            .iter()
            .map(|(_, v)| {
                Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })
            })
            .collect();
        let pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("custom"),
            color_attachments: &attachments,
            ..Default::default()
        });
        self.first_format = Some(views[0].0.format());
        self.pass = Some(pass.forget_lifetime());
    }

    /// Ends the render pass or the compute pass that is open.
    pub fn end(&mut self) {
        self.pass = None;
        self.compute = None;
        self.first_format = None;
        self.pipeline = None;
        self.compute_pipeline = None;
        self.writes.clear();
    }

    /// Starts a compute pass. `targets` and `buffers` are what its shaders write (@group(3): the targets
    /// first, then the buffers, in this order); everything else they only read.
    pub fn begin_compute(&mut self, buffers: &[&Buffer], targets: &[&Target]) {
        self.end();
        flush_uploads(self.encoder);
        self.writes = targets
            .iter()
            .map(|t| WriteResource::Target((*t).clone()))
            .chain(buffers.iter().map(|b| WriteResource::Buffer((*b).clone())))
            .collect();
        let pass = self.encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("custom compute"), timestamp_writes: None });
        self.compute = Some(pass.forget_lifetime());
    }

    pub fn bind_compute(&mut self, pipeline: &ComputePipeline) {
        let (Some(pass), Some(p)) = (&mut self.compute, &pipeline.0) else {
            crate::warn!("Frame::bind_compute: needs a compute pass and a pipeline");
            return;
        };
        let p = p.current();
        pass.set_pipeline(&p.pipeline);
        self.compute_pipeline = Some(p);
    }

    /// Runs the bound compute pipeline: groups of its workgroup_size threads.
    pub fn dispatch(&mut self, x: u32, y: u32, z: u32) {
        let Some(p) = self.compute_pipeline.clone() else {
            crate::warn!("Frame::dispatch: no compute pipeline bound");
            return;
        };
        let Some(groups) = self.bind_groups(&p.layouts) else { return };
        let Some(pass) = &mut self.compute else { return };
        for (index, group, offsets) in &groups {
            pass.set_bind_group(*index, group, offsets);
        }
        pass.dispatch_workgroups(x.max(1), y.max(1), z.max(1));
    }

    pub fn bind(&mut self, pipeline: &Pipeline) {
        let (Some(pass), Some(p)) = (&mut self.pass, &pipeline.0) else {
            crate::warn!("Frame::bind: needs a pass (Frame::begin) and a pipeline");
            return;
        };
        let p = p.current();
        pass.set_pipeline(&p.pipeline);
        self.pipeline = Some(p);
    }

    /// A target for the shaders: texture slot `slot` (@group(1) @binding(2 * slot) and its sampler after it).
    pub fn bind_target(&mut self, slot: usize, target: &Target) {
        if slot < MAX_SLOTS {
            self.textures[slot] = Some(Bound::Target(target.clone()));
        }
    }

    /// A texture for the shaders, in the same slots as bind_target.
    pub fn bind_texture(&mut self, slot: usize, texture: &Texture) {
        if slot < MAX_SLOTS {
            self.textures[slot] = Some(Bound::Texture(texture.clone()));
        }
    }

    /// A storage buffer: @group(2) @binding(slot).
    pub fn bind_storage(&mut self, slot: usize, buffer: &Buffer) {
        if slot < MAX_SLOTS {
            self.storage[slot] = Some(buffer.clone());
        }
    }

    pub fn bind_vertices(&mut self, buffer: &Buffer, offset: u64) {
        let (Some(pass), Some(b)) = (&mut self.pass, buffer.native()) else { return };
        pass.set_vertex_buffer(0, b.slice(offset..));
    }

    pub fn bind_indices(&mut self, buffer: &Buffer, offset: u64) {
        let (Some(pass), Some(b)) = (&mut self.pass, buffer.native()) else { return };
        pass.set_index_buffer(b.slice(offset..), wgpu::IndexFormat::Uint32);
    }

    /// Uniform `slot` (@group(0) @binding(slot), 1 or more: 0 is Globals), for the next draws. Up to 256 bytes.
    pub fn push(&mut self, slot: usize, bytes: &[u8]) {
        if slot == 0 || slot >= MAX_SLOTS {
            crate::warn!("Frame::push: slot {slot} is not 1..{}", MAX_SLOTS - 1);
            return;
        }
        if bytes.len() > UNIFORM_SLOT as usize {
            crate::warn!("Frame::push: {} bytes is more than 256", bytes.len());
        }
        match push_uniform(bytes) {
            Some(offset) => self.uniforms[slot] = Some(offset),
            None => crate::warn!("Frame::push: too many uniforms this frame"),
        }
    }

    /// The same for a plain value (a #[repr(C)] struct of floats laid out as WGSL wants).
    pub fn push_value<T: bytemuck::Pod>(&mut self, slot: usize, value: &T) {
        self.push(slot, bytemuck::bytes_of(value));
    }

    pub fn draw(&mut self, vertices: u32, instances: u32, first_vertex: u32, first_instance: u32) {
        if !self.prepare_draw() {
            return;
        }
        if let Some(pass) = &mut self.pass {
            pass.draw(first_vertex..first_vertex + vertices, first_instance..first_instance + instances);
        }
    }

    pub fn draw_indexed(&mut self, indices: u32, instances: u32, first_index: u32, vertex_offset: i32, first_instance: u32) {
        if !self.prepare_draw() {
            return;
        }
        if let Some(pass) = &mut self.pass {
            pass.draw_indexed(first_index..first_index + indices, vertex_offset, first_instance..first_instance + instances);
        }
    }

    /// Binds `pipeline` (made with Shader::fullscreen as its vertex shader) and covers the whole target.
    pub fn fullscreen(&mut self, pipeline: &Pipeline) {
        self.bind(pipeline);
        self.draw(3, 1, 0, 0);
    }

    /// This frame's sprites, text, shapes and UI, drawn into the pass's first target as BitMotor's 2D renderer
    /// would, without lighting: the camera, the layers in order, Glow added. The target must be Rgba8 or Rgba16F.
    pub fn draw_2d(&mut self) {
        let (Some(pass), Some(format)) = (&mut self.pass, self.first_format) else {
            crate::warn!("Frame::draw_2d: needs a pass (Frame::begin)");
            return;
        };
        let hdr = match format {
            wgpu::TextureFormat::Rgba16Float => true,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
            _ => {
                crate::warn!("Frame::draw_2d: the target must be Rgba8 or Rgba16F");
                return;
            }
        };
        self.renderer.draw_sprites_2d(pass, hdr, &ALL_LAYERS, self.batches, self.sprite_offset);
        self.pipeline = None;
    }

    /// Layer order helper for games that draw some layers themselves: only these layers.
    pub fn draw_2d_layers(&mut self, layers: &[Layer]) {
        let (Some(pass), Some(format)) = (&mut self.pass, self.first_format) else { return };
        let hdr = format == wgpu::TextureFormat::Rgba16Float;
        self.renderer.draw_sprites_2d(pass, hdr, layers, self.batches, self.sprite_offset);
        self.pipeline = None;
    }

    /// The wgpu objects, to call wgpu directly between BitMotor's calls.
    pub fn native_pass(&mut self) -> Option<&mut wgpu::RenderPass<'static>> {
        self.pass.as_mut()
    }
    pub fn native_compute_pass(&mut self) -> Option<&mut wgpu::ComputePass<'static>> {
        self.compute.as_mut()
    }

    fn prepare_draw(&mut self) -> bool {
        let Some(p) = self.pipeline.clone() else {
            if !self.warned {
                crate::warn!("Frame::draw: no pipeline bound (Frame::bind)");
                self.warned = true;
            }
            return false;
        };
        let Some(groups) = self.bind_groups(&p.layouts) else { return false };
        let Some(pass) = &mut self.pass else { return false };
        for (index, group, offsets) in &groups {
            pass.set_bind_group(*index, group, offsets);
        }
        true
    }

    fn missing(&mut self, what: String) -> Option<Vec<(u32, wgpu::BindGroup, Vec<u32>)>> {
        if !self.warned {
            crate::warn!("Frame: the shader needs {what}, which is not bound");
            self.warned = true;
        }
        None
    }

    fn bind_groups(&mut self, layouts: &Layouts) -> Option<Vec<(u32, wgpu::BindGroup, Vec<u32>)>> {
        let gpu = device()?;
        let mut out = Vec::new();
        for (g, slot) in layouts.groups.iter().enumerate() {
            let Some((layout, entries)) = slot else { continue };
            let g = g as u32;
            let mut views: Vec<(u32, wgpu::TextureView)> = Vec::new();
            let mut buffers: Vec<(u32, wgpu::Buffer)> = Vec::new();
            let mut samplers: Vec<(u32, &wgpu::Sampler)> = Vec::new();
            let mut offsets = Vec::new();
            let mut uniform_bindings = Vec::new();
            for (binding, kind) in entries {
                let b = *binding;
                match (g, kind) {
                    (0, Kind::Uniform) => {
                        let offset = if b == 0 { self.globals_offset } else { self.uniforms.get(b as usize).copied().flatten().unwrap_or(self.zero_offset) };
                        offsets.push(offset);
                        uniform_bindings.push(b);
                    }
                    (1, Kind::Texture { .. }) => {
                        let slot = (b / 2) as usize;
                        let view = match self.textures.get(slot).cloned().flatten() {
                            Some(Bound::Target(t)) => t.native().map(|(_, v)| v),
                            Some(Bound::Texture(t)) => self.renderer.texture_view(&t),
                            None => None,
                        };
                        let Some(view) = view else { return self.missing(format!("texture slot {slot}")) };
                        views.push((b, view));
                    }
                    (1, Kind::Sampler { .. }) => {
                        let slot = (b / 2) as usize;
                        let filter = match self.textures.get(slot).cloned().flatten() {
                            Some(Bound::Target(t)) => t.filter(),
                            Some(Bound::Texture(t)) => t.filter(),
                            None => Filter::Linear,
                        };
                        samplers.push((b, if filter == Filter::Nearest { &gpu.nearest } else { &gpu.smooth }));
                    }
                    (2, Kind::Storage { .. }) => {
                        let Some(buffer) = self.storage.get(b as usize).cloned().flatten().and_then(|s| s.native()) else {
                            return self.missing(format!("storage buffer {b}"));
                        };
                        buffers.push((b, buffer));
                    }
                    (3, Kind::StorageTexture { .. }) => {
                        let Some(WriteResource::Target(t)) = self.writes.get(b as usize).cloned() else {
                            return self.missing(format!("written target {b} (Frame::begin_compute)"));
                        };
                        let Some((_, view)) = t.native() else { return self.missing(format!("written target {b}")) };
                        views.push((b, view));
                    }
                    (3, Kind::Storage { .. }) => {
                        let Some(WriteResource::Buffer(buffer)) = self.writes.get(b as usize).cloned() else {
                            return self.missing(format!("written buffer {b} (Frame::begin_compute)"));
                        };
                        let Some(buffer) = buffer.native() else { return self.missing(format!("written buffer {b}")) };
                        buffers.push((b, buffer));
                    }
                    _ => {
                        if !self.warned {
                            crate::warn!("Frame: @group({g}) @binding({b}) is not what BitMotor puts there (see render::gpu)");
                            self.warned = true;
                        }
                        return None;
                    }
                }
            }
            let mut list: Vec<wgpu::BindGroupEntry> = Vec::new();
            for b in &uniform_bindings {
                list.push(wgpu::BindGroupEntry {
                    binding: *b,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &gpu.uniforms,
                        offset: 0,
                        size: wgpu::BufferSize::new(UNIFORM_SLOT),
                    }),
                });
            }
            for (b, v) in &views {
                list.push(wgpu::BindGroupEntry { binding: *b, resource: wgpu::BindingResource::TextureView(v) });
            }
            for (b, s) in &samplers {
                list.push(wgpu::BindGroupEntry { binding: *b, resource: wgpu::BindingResource::Sampler(s) });
            }
            for (b, buffer) in &buffers {
                list.push(wgpu::BindGroupEntry { binding: *b, resource: buffer.as_entire_binding() });
            }
            list.sort_by_key(|e| e.binding);
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &list });
            out.push((g, group, offsets));
        }
        Some(out)
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod reload_tests {
    use super::*;

    const ONE: &str = "@group(0) @binding(0) var<uniform> a: vec4<f32>;\n@fragment fn main() -> @location(0) vec4<f32> { return a; }\n";
    const TWO: &str = "@group(2) @binding(0) var<storage, read> b: array<vec4<f32>>;\n@fragment fn main() -> @location(0) vec4<f32> { return b[0]; }\n";

    #[test]
    fn a_changed_file_reloads_its_shaders_and_a_broken_one_keeps_the_old_code() {
        let folder = std::env::temp_dir().join(format!("bitmotor_reload_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tint.wgsl");
        std::fs::write(&path, ONE).unwrap();
        let shader = Shader::load(&path, ShaderStage::Fragment);
        let data = shader.0.clone().unwrap();
        assert!(data.compiled().bindings.contains_key(&(0, 0)));

        std::fs::write(&path, TWO).unwrap();
        assert!(reload::changed(&path));
        assert_eq!(data.version.get(), 1);
        assert!(data.compiled().bindings.contains_key(&(2, 0)));

        std::fs::write(&path, "this is not wgsl").unwrap();
        assert!(!reload::changed(&path));
        assert_eq!(data.version.get(), 1);
        assert!(data.compiled().bindings.contains_key(&(2, 0)));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
