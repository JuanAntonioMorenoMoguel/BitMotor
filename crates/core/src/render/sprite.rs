//! Drawing sprites. Call sprite::draw during draw (a scene's, a manager's or the game's); the frame is put
//! together at the end, layer by layer.
//!     sprite::draw(&Sprite2D { region: atlas.sprite("tree"), position: vec2(120.0, 80.0), depth: 80.0, ..Default::default() });
//!     sprite::draw(&Sprite2D { region: heart.clone(), position: vec2(4.0, 4.0), layer: Layer::Hud, ..Default::default() });

use super::camera::{self, Camera2D};
use super::texture::{Filter, Region, Texture};
use crate::colors::{self, Color};
use crate::math::{clamp, Rect, Vec2};
use std::cell::RefCell;

/// From back to front. Background, World, Glow and Overlay move with the camera; Hud stays on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// Skies and far scenery, behind everything.
    Background,
    /// The game itself, sorted by depth (the y of the feet makes things walk in front or behind).
    #[default]
    World,
    /// Added on top of the world (fire, magic, sparks): it brightens instead of covering.
    Glow,
    /// On top of the world but still in it (health bars, damage numbers).
    Overlay,
    /// The interface, fixed on the screen.
    Hud,
}

pub const ALL_LAYERS: [Layer; 5] = [Layer::Background, Layer::World, Layer::Glow, Layer::Overlay, Layer::Hud];

#[derive(Clone, Debug)]
pub struct Sprite2D {
    pub region: Region,
    /// Where the region's pivot goes: world pixels, or screen pixels in the Hud layer.
    pub position: Vec2,
    /// Radians, clockwise on the screen, around the pivot.
    pub rotation: f32,
    pub scale: Vec2,
    /// Overrides the region's pivot, as a fraction of its size: (0.5, 0.5) is the centre.
    pub origin: Option<Vec2>,
    /// Multiplies the texture's colour (and alpha). White leaves it as it is.
    pub color: Color,
    /// Mirrors it left to right (the pivot mirrors with it).
    pub flip: bool,
    /// 0..1 towards plain white: the classic hit flash.
    pub flash: f32,
    pub layer: Layer,
    /// Order inside the World layer, from low (behind) to high (in front). Equal depths keep the draw order.
    pub depth: f32,
}

impl Default for Sprite2D {
    fn default() -> Self {
        Self {
            region: Region::default(),
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::splat(1.0),
            origin: None,
            color: colors::WHITE,
            flip: false,
            flash: 0.0,
            layer: Layer::World,
            depth: 0.0,
        }
    }
}

/// What the sprite shader reads for each sprite (64 bytes; see shaders/sprite.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SpriteInstance {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub u: f32,
    pub v: f32,
    pub u_width: f32,
    pub v_height: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
    pub rotation: f32,
    pub flash: f32,
    pub pivot_x: f32,
    pub pivot_y: f32,
}

#[derive(Clone)]
pub(crate) struct QueuedSprite {
    pub instance: SpriteInstance,
    pub source: Texture,
    pub layer: Layer,
    pub depth: f32,
}

/// A run of instances with the same texture and layer: one draw call.
#[derive(Clone)]
pub(crate) struct SpriteBatch {
    pub source: Texture,
    pub layer: Layer,
    pub first: u32,
    pub count: u32,
}

/// What a RenderTexture got between begin and end this frame.
pub(crate) struct TargetDraw {
    pub target: Texture,
    pub clear: bool,
    pub clear_color: Color,
    pub queue: Vec<QueuedSprite>,
    pub batches: Vec<SpriteBatch>,
}

#[derive(Default)]
pub(crate) struct State {
    pub queue: Vec<QueuedSprite>,
    pub targets: Vec<TargetDraw>,
    pub inside: bool,
    pub screen_queue: Vec<QueuedSprite>,
    pub clips: Vec<Rect>,
    pub screen_camera: Camera2D,
}

thread_local! {
    pub(crate) static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Queues the sprite for this frame. An empty region draws nothing.
pub fn draw(sprite: &Sprite2D) {
    if !sprite.region.is_some() {
        return;
    }
    let camera = if sprite.layer == Layer::Hud { None } else { Some(camera::current_camera()) };
    let mut instance = make_instance(sprite, camera.as_ref());
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if sprite.layer == Layer::Hud {
            if let Some(clip) = s.clips.last() {
                if !clip_instance(&mut instance, clip) {
                    return;
                }
            }
        }
        s.queue.push(QueuedSprite { instance, source: sprite.region.source.clone(), layer: sprite.layer, depth: sprite.depth });
    });
}

/// Cuts what is drawn in the Hud layer to `area`, in screen pixels, until pop_clip. Clips nest. Rotated
/// sprites are not cut: they are only left out when they are wholly outside.
pub fn push_clip(area: Rect) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let mut clip = if area.width > 0.0 && area.height > 0.0 { area } else { Rect::new(area.x, area.y, 0.0, 0.0) };
        if let Some(last) = s.clips.last() {
            clip = last.intersection(&clip);
        }
        s.clips.push(clip);
    });
}

pub fn pop_clip() {
    STATE.with(|s| {
        if s.borrow_mut().clips.pop().is_none() {
            crate::warn!("sprite::pop_clip without a push_clip");
        }
    });
}

/// The clip in force; None when there is none.
pub fn clip() -> Option<Rect> {
    STATE.with(|s| s.borrow().clips.last().copied())
}

/// Takes every clip away (and gives them back): popups drawn at the end of the frame are not cut.
pub fn take_clips() -> Vec<Rect> {
    STATE.with(|s| std::mem::take(&mut s.borrow_mut().clips))
}
pub fn restore_clips(clips: Vec<Rect>) {
    STATE.with(|s| s.borrow_mut().clips = clips);
}

/// The centre of what is being drawn now: the screen's, or the RenderTexture's.
pub(crate) fn view_center() -> Vec2 {
    STATE.with(|s| {
        let s = s.borrow();
        if s.inside {
            s.targets.last().map_or(Vec2::ZERO, |t| t.target.size() * 0.5)
        } else {
            crate::screen::center()
        }
    })
}

pub(crate) fn make_instance(sprite: &Sprite2D, camera: Option<&Camera2D>) -> SpriteInstance {
    let region = &sprite.region;
    let mut size = region.size() * sprite.scale;
    let mut position = sprite.position;
    let mut rotation = sprite.rotation;
    if let Some(camera) = camera {
        position = camera.to_screen(position);
        size = size * camera.zoom;
        rotation -= camera.rotation + camera.shake_angle();
    }
    let (pivot_x, pivot_y) = match sprite.origin {
        Some(o) => (o.x, o.y),
        None => (
            if region.area.width > 0.0 { region.pivot.x / region.area.width } else { 0.0 },
            if region.area.height > 0.0 { region.pivot.y / region.area.height } else { 0.0 },
        ),
    };
    SpriteInstance {
        x: position.x,
        y: position.y,
        width: if sprite.flip { -size.x } else { size.x },
        height: size.y,
        u: region.area.x,
        v: region.area.y,
        u_width: region.area.width,
        v_height: region.area.height,
        r: sprite.color.r,
        g: sprite.color.g,
        b: sprite.color.b,
        a: sprite.color.a,
        rotation,
        flash: clamp(sprite.flash, 0.0, 1.0),
        pivot_x,
        pivot_y,
    }
}

/// Cuts a Hud sprite to `clip` (screen pixels). false if nothing of it is left.
pub(crate) fn clip_instance(s: &mut SpriteInstance, clip: &Rect) -> bool {
    let flipped = s.width < 0.0;
    let (width, height) = (s.width.abs(), s.height);
    let pivot_x = if flipped { 1.0 - s.pivot_x } else { s.pivot_x };
    if s.rotation != 0.0 {
        let reach = (width * width + height * height).sqrt();
        return Rect::new(s.x - reach, s.y - reach, reach * 2.0, reach * 2.0).overlaps(clip);
    }
    let left = (s.x - pivot_x * width + 0.5).floor();
    let top = (s.y - s.pivot_y * height + 0.5).floor();
    let bounds = Rect::new(left, top, width, height);
    if clip.contains_rect(&bounds) {
        return true;
    }
    if !bounds.overlaps(clip) || width <= 0.0 || height <= 0.0 {
        return false;
    }
    let cut = bounds.intersection(clip);
    let a = (cut.x - left) / width;
    let b = (cut.right() - left) / width;
    let c = (cut.y - top) / height;
    let d = (cut.bottom() - top) / height;
    let u = if flipped { 1.0 - b } else { a };
    s.u += u * s.u_width;
    s.u_width *= b - a;
    s.v += c * s.v_height;
    s.v_height *= d - c;
    s.x = cut.x;
    s.y = cut.y;
    s.width = if flipped { -cut.width } else { cut.width };
    s.height = cut.height;
    s.pivot_x = if flipped { 1.0 } else { 0.0 };
    s.pivot_y = 0.0;
    true
}

/// Orders the queue by layer (World by depth, keeping the draw order on ties) and groups it into batches.
pub(crate) fn build_sprites(queue: &[QueuedSprite], instances: &mut Vec<SpriteInstance>, batches: &mut Vec<SpriteBatch>) {
    instances.clear();
    batches.clear();
    let mut order: Vec<usize> = (0..queue.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&queue[a], &queue[b]);
        if x.layer != y.layer {
            return x.layer.cmp(&y.layer);
        }
        if x.layer == Layer::World {
            return x.depth.partial_cmp(&y.depth).unwrap_or(std::cmp::Ordering::Equal);
        }
        std::cmp::Ordering::Equal
    });
    instances.reserve(queue.len());
    for index in order {
        let sprite = &queue[index];
        let same = batches.last().is_some_and(|b| b.source == sprite.source && b.layer == sprite.layer);
        if !same {
            batches.push(SpriteBatch { source: sprite.source.clone(), layer: sprite.layer, first: instances.len() as u32, count: 0 });
        }
        if let Some(b) = batches.last_mut() {
            b.count += 1;
        }
        instances.push(sprite.instance);
    }
}

/// Back to the default camera and empty queues (sprites and lights), at the start of each frame.
pub(crate) fn reset() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.inside = false;
        s.targets.clear();
        s.screen_queue.clear();
        s.queue.clear();
        s.clips.clear();
    });
    super::light::clear_lights();
    camera::set_camera(&camera::default_camera());
}

// ---------------------------------------------------------------- RenderTexture

/// A texture the game draws into, then uses like any other: minimaps, portraits, a menu drawn once and kept.
/// Between begin and end, sprite::draw, text and the UI's shapes go into it instead of the screen, in its own
/// pixels. It is drawn at the end of the frame, before the screen; a frame with no begin keeps the last image.
///     let minimap = RenderTexture::new(64, 64, Filter::Nearest);
///     minimap.begin(colors::BLACK);
///     ui::rect(room * 0.1, colors::GRAY);
///     minimap.end();
///     sprite::draw(&Sprite2D { region: minimap.full(Vec2::ZERO), position: vec2(250.0, 10.0), layer: Layer::Hud, ..Default::default() });
/// Everything in it is drawn plainly, in the order of the layers: no lights, normal maps, bloom or effects.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct RenderTexture {
    image: Texture,
}

impl RenderTexture {
    /// An empty (transparent) texture of that size. It can be made before the window opens.
    pub fn new(width: u32, height: u32, filter: Filter) -> RenderTexture {
        if width == 0 || height == 0 {
            crate::error!("RenderTexture::new: {width}x{height} is empty");
            return RenderTexture::default();
        }
        RenderTexture { image: Texture::new_target(width, height, filter) }
    }
    /// From now on, drawing goes into it, over `clear`. One at a time.
    pub fn begin(&self, clear: Color) {
        if self.image.is_some() {
            begin_target_draw(&self.image, true, clear);
        }
    }
    /// The same, drawing over what it already has.
    pub fn resume(&self) {
        if self.image.is_some() {
            begin_target_draw(&self.image, false, colors::TRANSPARENT);
        }
    }
    /// Back to the screen.
    pub fn end(&self) {
        let ours = STATE.with(|s| {
            let s = s.borrow();
            s.inside && s.targets.last().is_some_and(|t| t.target == self.image)
        });
        if ours {
            end_target_draw();
        } else if self.image.is_some() {
            crate::warn!("RenderTexture::end without its begin");
        }
    }
    pub fn source(&self) -> &Texture {
        &self.image
    }
    pub fn full(&self, pivot: Vec2) -> Region {
        self.image.full(pivot)
    }
    pub fn width(&self) -> u32 {
        self.image.width()
    }
    pub fn height(&self) -> u32 {
        self.image.height()
    }
    pub fn size(&self) -> Vec2 {
        self.image.size()
    }
    pub fn is_some(&self) -> bool {
        self.image.is_some()
    }
}

fn begin_target_draw(target: &Texture, clear: bool, color: Color) -> bool {
    let ok = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.inside {
            return false;
        }
        s.screen_queue = std::mem::take(&mut s.queue);
        s.screen_camera = camera::current_camera();
        s.inside = true;
        s.targets.push(TargetDraw { target: target.clone(), clear, clear_color: color, queue: Vec::new(), batches: Vec::new() });
        true
    });
    if !ok {
        crate::error!("RenderTexture::begin: another one is still open (end it first)");
        return false;
    }
    camera::set_camera(&camera::default_camera());
    true
}

pub(crate) fn end_target_draw() {
    let camera = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.inside {
            return None;
        }
        let queue = std::mem::take(&mut s.queue);
        if let Some(t) = s.targets.last_mut() {
            t.queue = queue;
        }
        s.queue = std::mem::take(&mut s.screen_queue);
        s.inside = false;
        Some(s.screen_camera)
    });
    if let Some(c) = camera {
        camera::set_camera(&c);
    }
}

pub(crate) fn in_target_draw() -> bool {
    STATE.with(|s| s.borrow().inside)
}

/// screen::clear inside a RenderTexture: drops what it got and clears it with `color`.
pub(crate) fn clear_target_draw(color: Color) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.inside {
            return;
        }
        s.queue.clear();
        if let Some(t) = s.targets.last_mut() {
            t.clear = true;
            t.clear_color = color;
        }
    });
}

#[allow(dead_code)]
pub(crate) fn texture_filter(texture: &Texture) -> Filter {
    texture.filter()
}

/// Internal: what other BitMotor crates (Text, UI) need to see of the queue, for their tests.
pub mod detail {
    use super::*;

    /// One queued sprite, as the renderer will get it.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Queued {
        /// Top-left corner on screen (after the camera, for World sprites) and size in pixels.
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
        /// Radians.
        pub rotation: f32,
        pub color: Color,
        pub layer: Layer,
        pub depth: f32,
    }

    /// The sprites queued so far this frame, in order.
    pub fn queued() -> Vec<Queued> {
        STATE.with(|s| {
            s.borrow()
                .queue
                .iter()
                .map(|q| Queued {
                    x: q.instance.x,
                    y: q.instance.y,
                    width: q.instance.width,
                    height: q.instance.height,
                    rotation: q.instance.rotation,
                    color: Color::new(q.instance.r, q.instance.g, q.instance.b, q.instance.a),
                    layer: q.layer,
                    depth: q.depth,
                })
                .collect()
        })
    }

    /// Empties the queues, as at the start of a frame.
    pub fn reset() {
        super::reset();
    }

    /// Sorts and batches the queue as the renderer does at the end of a frame; the number of instances.
    pub fn build() -> usize {
        let (mut instances, mut batches) = (Vec::new(), Vec::new());
        STATE.with(|s| build_sprites(&s.borrow().queue, &mut instances, &mut batches));
        instances.len()
    }
}
