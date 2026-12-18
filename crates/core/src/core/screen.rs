//! The drawing surface, in logical pixels (Config::width x Config::height). When the window has another shape,
//! the image is scaled as much as fits and centred, with black bars (by whole steps unless integer scaling is
//! off).
//!     screen::clear(colors::NAVY);
//!     let middle = screen::center();
//!     let mouse = screen::to_logical(window_pixel);
//!     if input::key_pressed(Key::F12) { screen::screenshot(None); }

use crate::colors::Color;
use crate::math::{Rect, Vec2};
use std::cell::Cell;
use std::path::Path;

thread_local! {
    static LOGICAL: Cell<Vec2> = const { Cell::new(Vec2::ZERO) };
    static INTEGER: Cell<bool> = const { Cell::new(true) };
    static NATIVE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn set_logical(size: Vec2, integer: bool) {
    LOGICAL.with(|l| l.set(Vec2::new(size.x.max(0.0), size.y.max(0.0))));
    INTEGER.with(|i| i.set(integer));
}

pub(crate) fn set_native_resolution(native: bool) {
    NATIVE.with(|n| n.set(native));
}

/// The logical size; the window's size in pixels when there is no logical resolution.
pub fn size() -> Vec2 {
    let logical = LOGICAL.with(Cell::get);
    if logical.x > 0.0 && logical.y > 0.0 { logical } else { crate::window::size() }
}
pub fn width() -> f32 {
    size().x
}
pub fn height() -> f32 {
    size().y
}
pub fn center() -> Vec2 {
    size() * 0.5
}

/// Fills the screen with a colour, covering everything drawn before it this frame. The loop already clears
/// to black before each draw.
pub fn clear(color: Color) {
    crate::render::renderer::clear_screen(color);
}

/// Covers the screen (below nothing: on top of the Hud) with `color`, blending by its alpha.
pub fn fill(color: Color) {
    crate::render::renderer::fill(color, None);
}
/// The same over an area, in logical pixels.
pub fn fill_area(area: Rect, color: Color) {
    crate::render::renderer::fill(color, Some(area));
}

/// Saves this frame as a PNG (or BMP if the name ends in .bmp) when it finishes drawing. Relative paths go to
/// files::save_path; None: "Screenshots/<date>_<time>.png". `--screenshot file.png` on the command line saves
/// the last frame of a `--frames N` run.
pub fn screenshot(path: Option<&Path>) {
    let file = match path {
        Some(p) => p.to_path_buf(),
        None => {
            let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            format!("Screenshots/{seconds}.png").into()
        }
    };
    crate::render::renderer::request_screenshot(crate::data::save_file_path(file));
}

/// The size in pixels of the image the game draws: size(), or with Config::native_resolution (and a
/// CustomRenderer) the size the logical screen has in the window.
pub fn pixel_size() -> Vec2 {
    let logical = size();
    if !NATIVE.with(Cell::get) || !crate::render::gpu::has_custom_renderer() {
        return logical;
    }
    let view = viewport();
    if view.width < 1.0 || view.height < 1.0 {
        return logical; // no window, or minimised
    }
    Vec2::new(view.width.round(), view.height.round())
}

/// Where a logical screen sits inside a window of that size.
pub fn letterbox(window: Vec2, logical: Vec2, integer: bool) -> Rect {
    if logical.x <= 0.0 || logical.y <= 0.0 || window.x <= 0.0 || window.y <= 0.0 {
        return Rect::at(Vec2::ZERO, window);
    }
    let mut scale = (window.x / logical.x).min(window.y / logical.y);
    if integer && scale >= 1.0 {
        scale = scale.floor();
        let size = logical * scale;
        let corner = (window - size) * 0.5;
        return Rect::at(Vec2::new(corner.x.floor(), corner.y.floor()), size);
    }
    let size = logical * scale;
    Rect::at((window - size) * 0.5, size)
}

pub(crate) fn viewport_for(window: Vec2) -> Rect {
    letterbox(window, LOGICAL.with(Cell::get), INTEGER.with(Cell::get))
}

/// Where the logical screen sits inside the window, in window pixels.
pub fn viewport() -> Rect {
    viewport_for(crate::window::size())
}

/// Window pixels -> logical pixels. Points on the black bars fall outside 0..size().
pub fn to_logical(window_pixel: Vec2) -> Vec2 {
    let view = viewport();
    if view.width <= 0.0 || view.height <= 0.0 {
        return window_pixel;
    }
    (window_pixel - view.position()) * (size() / view.size())
}

/// Logical pixels -> window pixels.
pub fn to_window(logical: Vec2) -> Vec2 {
    let view = viewport();
    let size = size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return logical;
    }
    view.position() + logical * (view.size() / size)
}

/// Scaling by whole steps (black bars, every logical pixel the same size) or filling as much as fits.
pub fn set_integer_scaling(integer: bool) {
    INTEGER.with(|i| i.set(integer));
}
pub fn integer_scaling() -> bool {
    INTEGER.with(Cell::get)
}
