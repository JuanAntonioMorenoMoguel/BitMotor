//! Images the GPU can draw. Copies are cheap and share the same image; it is freed with the last copy.
//!     let hero = Texture::load("hero.png", Filter::Nearest);     // relative paths: files::asset_path
//!     if !hero.is_some() { error!("no hero"); }                  // a failed load logs why and stays empty
//!     sprite::draw(&Sprite2D { region: hero.full(Vec2::ZERO), position: vec2(10.0, 20.0), ..Default::default() });
//! Loading works before the window opens: the image goes to the GPU as soon as there is one.

use crate::math::{Rect, Vec2};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// How the texture looks when scaled: Nearest keeps hard pixels (pixel art), Linear smooths them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    Nearest,
    Linear,
}

/// The image behind a Texture: its pixels wait in memory until there is a GPU, then go up.
pub(crate) struct TextureData {
    pub width: u32,
    pub height: u32,
    pub filter: Filter,
    pub pixels: RefCell<Vec<u8>>,
    pub normals: RefCell<Texture>,
    /// A RenderTexture's: made empty on the GPU and drawn into, never uploaded.
    pub target: bool,
    pub gpu: RefCell<Option<super::renderer::GpuImage>>,
}

#[derive(Clone, Default)]
pub struct Texture(pub(crate) Option<Rc<TextureData>>);

impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Texture({}x{})", self.width(), self.height())
    }
}

/// Decoded RGBA pixels (straight alpha, rows from the top).
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Reads PNG, JPG, BMP or TGA. Relative paths: files::asset_path. None (logged) if it cannot be read.
pub fn load_image(path: impl AsRef<Path>) -> Option<Image> {
    let path = path.as_ref();
    let full = if path.is_relative() { crate::files::asset_path(path) } else { path.to_path_buf() };
    let Some(bytes) = crate::files::read_bytes(&full) else {
        crate::error!("Cannot read the image {}", full.display());
        return None;
    };
    match decode_image(&bytes) {
        Ok(image) => Some(image),
        Err(e) => {
            crate::error!("Cannot decode the image {}: {e}", full.display());
            None
        }
    }
}

/// Decodes an image file in memory.
pub fn decode_image(bytes: &[u8]) -> Result<Image, String> {
    let decoded = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let rgba = decoded.to_rgba8();
    Ok(Image { width: rgba.width(), height: rgba.height(), pixels: rgba.into_raw() })
}

/// Writes a PNG (or BMP if the name ends in .bmp). false if it fails (logged).
pub fn save_image(image: &Image, path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    let bmp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bmp"));
    let format = if bmp { image::ImageFormat::Bmp } else { image::ImageFormat::Png };
    let mut bytes = std::io::Cursor::new(Vec::new());
    let Some(buffer) = image::RgbaImage::from_raw(image.width, image.height, image.pixels.clone()) else {
        crate::error!("Cannot encode the image {}: wrong size", path.display());
        return false;
    };
    let result = buffer.write_to(&mut bytes, format);
    if let Err(e) = result {
        crate::error!("Cannot encode the image {}: {e}", path.display());
        return false;
    }
    crate::files::write_bytes(path, &bytes.into_inner())
}

impl Texture {
    /// An empty (transparent) texture... of nothing: is_some() is false.
    pub const NONE: Texture = Texture(None);

    /// PNG, JPG, BMP or TGA. An empty texture (and a log error) if it cannot be read.
    pub fn load(path: impl AsRef<Path>, filter: Filter) -> Texture {
        match load_image(path) {
            Some(image) => Texture::from_pixels(image.width, image.height, image.pixels, filter),
            None => Texture::NONE,
        }
    }

    /// Straight-alpha RGBA bytes, row by row from the top (width * height * 4 of them).
    pub fn from_pixels(width: u32, height: u32, rgba: Vec<u8>, filter: Filter) -> Texture {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            crate::error!("Texture::from_pixels: {width}x{height} needs {} bytes, got {}", width * height * 4, rgba.len());
            return Texture::NONE;
        }
        Texture(Some(Rc::new(TextureData {
            width,
            height,
            filter,
            pixels: RefCell::new(rgba),
            normals: RefCell::new(Texture::NONE),
            target: false,
            gpu: RefCell::new(None),
        })))
    }

    pub(crate) fn new_target(width: u32, height: u32, filter: Filter) -> Texture {
        Texture(Some(Rc::new(TextureData {
            width,
            height,
            filter,
            pixels: RefCell::new(Vec::new()),
            normals: RefCell::new(Texture::NONE),
            target: true,
            gpu: RefCell::new(None),
        })))
    }

    /// False for an empty texture (never loaded, or the load failed).
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
    pub fn width(&self) -> u32 {
        self.0.as_ref().map_or(0, |d| d.width)
    }
    pub fn height(&self) -> u32 {
        self.0.as_ref().map_or(0, |d| d.height)
    }
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width() as f32, self.height() as f32)
    }
    pub fn filter(&self) -> Filter {
        self.0.as_ref().map_or(Filter::Nearest, |d| d.filter)
    }
    /// The normal map that lights this texture in the World layer (same size; xy: the normal, alpha: how
    /// much the pixel glows by itself). Without one, it is flat.
    pub fn set_normals(&self, normals: &Texture) {
        if let Some(d) = &self.0 {
            *d.normals.borrow_mut() = normals.clone();
            if let Some(g) = d.gpu.borrow_mut().as_mut() {
                g.bind = None;
            }
        }
    }
    pub fn normals(&self) -> Texture {
        self.0.as_ref().map_or(Texture::NONE, |d| d.normals.borrow().clone())
    }
    /// The whole image as a Region, with its pivot at `pivot` (in pixels).
    pub fn full(&self, pivot: Vec2) -> Region {
        Region { source: self.clone(), area: Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32), pivot, ..Default::default() }
    }
    /// The rectangle `area` of the image as a Region (pivot at its top-left corner).
    pub fn region(&self, area: Rect) -> Region {
        Region { source: self.clone(), area, ..Default::default() }
    }
    pub(crate) fn key(&self) -> usize {
        self.0.as_ref().map_or(0, |d| Rc::as_ptr(d) as usize)
    }
}

/// A piece of a texture to draw: the rectangle `area` in the texture's pixels, and the `pivot` (inside that
/// rectangle, in its pixels) that sits on Sprite2D::position and turns with rotation.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub source: Texture,
    pub area: Rect,
    pub pivot: Vec2,
    /// Texture pixels per screen pixel: 2 draws a sprite made at double detail at its normal size.
    pub density: f32,
    /// Which sprite of its Atlas this is (for Atlas::socket); -1 if it is not from an atlas.
    pub id: i32,
}

impl Default for Region {
    fn default() -> Self {
        Self { source: Texture::NONE, area: Rect::default(), pivot: Vec2::default(), density: 1.0, id: -1 }
    }
}

impl Region {
    /// Size on screen at scale 1.
    pub fn size(&self) -> Vec2 {
        self.area.size() * (1.0 / if self.density > 0.0 { self.density } else { 1.0 })
    }
    /// False when there is nothing to draw (no texture or an empty rectangle).
    pub fn is_some(&self) -> bool {
        self.source.is_some() && self.area.width > 0.0 && self.area.height > 0.0
    }
}

/// The next mipmap level of RGBA8 pixels: each pixel the average of the 2x2 below it (the last row or
/// column repeats when a side is odd), rounded to nearest.
pub(crate) fn half_size(pixels: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let (width, height) = (width as usize, height as usize);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h as usize {
        let (y0, y1) = ((2 * y).min(height - 1), (2 * y + 1).min(height - 1));
        for x in 0..w as usize {
            let (x0, x1) = ((2 * x).min(width - 1), (2 * x + 1).min(width - 1));
            for c in 0..4 {
                let at = |x: usize, y: usize| pixels[(y * width + x) * 4 + c] as u32;
                out.push(((at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4) as u8);
            }
        }
    }
    (out, w, h)
}
